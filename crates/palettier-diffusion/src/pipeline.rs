use crate::weights::ResolvedWeights;
use candle_core::quantized::{QTensor, gguf_file};
use candle_core::{DType, Device, IndexOp, Tensor};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use candle_nn::VarBuilder;
use candle_transformers::models::flux::{self, WithForward};
use candle_transformers::models::quantized_t5;
use candle_transformers::models::stable_diffusion::clip;
use candle_transformers::quantized_var_builder::VarBuilder as QVarBuilder;
use palettier_domain::error::{DomainError, DomainResult};
use palettier_domain::i18n::Locale;
use palettier_domain::image::PixelMap;
use std::sync::OnceLock;
use tokenizers::Tokenizer;

const T5_XXL_CONFIG_JSON: &str = r#"{
  "vocab_size": 32128,
  "d_model": 4096,
  "d_kv": 64,
  "d_ff": 10240,
  "num_layers": 24,
  "num_heads": 64,
  "relative_attention_num_buckets": 32,
  "relative_attention_max_distance": 128,
  "dropout_rate": 0.1,
  "layer_norm_epsilon": 1e-6,
  "initializer_factor": 1.0,
  "feed_forward_proj": "gated-gelu",
  "is_encoder_decoder": true,
  "pad_token_id": 0,
  "eos_token_id": 1
}"#;

#[derive(Debug, Clone)]
pub struct NativeGenerationRequest {
    pub unpainted: PixelMap,
    pub reference: Option<PixelMap>,
    pub prompt: String,
    /// Longest edge of the generated image in pixels (input is up- or down-scaled to it).
    pub max_edge: usize,
    pub steps: usize,
    pub guidance: f64,
    pub seed: u64,
}

static CACHED_DEVICE: OnceLock<(Device, &'static str)> = OnceLock::new();

/// Selects Metal GPU when compiled with `metal` feature and available, otherwise CPU (Accelerate/rayon).
pub fn select_device() -> (Device, &'static str) {
    CACHED_DEVICE
        .get_or_init(|| {
            #[cfg(feature = "metal")]
            {
                // Upstream `candle-core::Device::new_metal` panics (`swap_remove(0)`) if no Metal
                // adapter is exposed (e.g. headless sandbox/CI), so guard the one-time probe.
                if let Ok(Ok(dev)) = std::panic::catch_unwind(|| Device::new_metal(0)) {
                    return (dev, "Metal GPU (Apple Silicon)");
                }
            }
            (Device::Cpu, "CPU (Accelerate)")
        })
        .clone()
}

pub fn device_summary(locale: Locale) -> String {
    let (_, label) = select_device();
    format!("{}: {label}", locale.tr("Accélération", "Acceleration"))
}

fn target_dimensions(w: usize, h: usize, max_edge: usize) -> (usize, usize) {
    let max_edge = max_edge.clamp(256, 1024) as f64;
    let scale = max_edge / (w.max(h).max(1) as f64);
    let tw = ((w as f64 * scale) / 16.0).round().max(16.0) as usize * 16;
    let th = ((h as f64 * scale) / 16.0).round().max(16.0) as usize * 16;
    (tw.min(1024), th.min(1024))
}

/// Converts a `PixelMap` into a `[1, 3, H, W]` float tensor normalized to `[-1.0, 1.0]`.
pub fn pixel_map_to_nchw(
    map: &PixelMap,
    target_w: usize,
    target_h: usize,
    device: &Device,
) -> DomainResult<Tensor> {
    if map.width == 0 || map.height == 0 || map.argb.is_empty() {
        return Err(DomainError::InvalidArgument(
            "Image d'entrée vide pour la diffusion.".to_string(),
        ));
    }
    let hw = target_w * target_h;
    let mut r_ch = Vec::with_capacity(hw);
    let mut g_ch = Vec::with_capacity(hw);
    let mut b_ch = Vec::with_capacity(hw);

    // Bilinear resampling: nearest-neighbour upscaling would hand blocky pixels to the model.
    let channel = |px: u32, shift: u32| ((px >> shift) & 0xFF) as f32;
    let sample = |x: usize, y: usize| map.argb[y * map.width + x];
    let scale_x = map.width as f32 / target_w as f32;
    let scale_y = map.height as f32 / target_h as f32;
    for ty in 0..target_h {
        let fy = ((ty as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (map.height - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(map.height - 1);
        let wy = fy - y0 as f32;
        for tx in 0..target_w {
            let fx = ((tx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (map.width - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(map.width - 1);
            let wx = fx - x0 as f32;
            let (p00, p10, p01, p11) = (sample(x0, y0), sample(x1, y0), sample(x0, y1), sample(x1, y1));
            let lerp = |shift: u32| {
                let top = channel(p00, shift) * (1.0 - wx) + channel(p10, shift) * wx;
                let bottom = channel(p01, shift) * (1.0 - wx) + channel(p11, shift) * wx;
                (top * (1.0 - wy) + bottom * wy) / 127.5 - 1.0
            };
            r_ch.push(lerp(16));
            g_ch.push(lerp(8));
            b_ch.push(lerp(0));
        }
    }

    let mut data = Vec::with_capacity(hw * 3);
    data.extend_from_slice(&r_ch);
    data.extend_from_slice(&g_ch);
    data.extend_from_slice(&b_ch);

    Tensor::from_vec(data, (1, 3, target_h, target_w), device)
        .map_err(|e| DomainError::Service(format!("Tensor image erreur: {e}")))
}

/// Converts a `[1, 3, H, W]` decoded float tensor in `[-1.0, 1.0]` back to an ARGB [`PixelMap`].
pub fn nchw_to_pixel_map(tensor: &Tensor) -> DomainResult<PixelMap> {
    let squeezed = tensor
        .squeeze(0)
        .and_then(|t| t.to_dtype(DType::F32))
        .and_then(|t| t.to_device(&Device::Cpu))
        .map_err(|e| DomainError::Service(format!("Conversion tensor sortie: {e}")))?;
    let (c, h, w) = squeezed
        .dims3()
        .map_err(|e| DomainError::Service(format!("Dimensions sortie invalides: {e}")))?;
    if c < 3 {
        return Err(DomainError::Service(
            "Le tenseur décodé ne contient pas 3 canaux RGB.".to_string(),
        ));
    }
    let raw = squeezed
        .flatten_all()
        .and_then(|t| t.to_vec1::<f32>())
        .map_err(|e| DomainError::Service(format!("Lecture pixels sortie: {e}")))?;
    let hw = h * w;
    let mut argb = Vec::with_capacity(hw);
    let to_u8 = |v: f32| -> u32 { (((v + 1.0) * 0.5).clamp(0.0, 1.0) * 255.0).round() as u32 };
    for i in 0..hw {
        let r = to_u8(raw[i]);
        let g = to_u8(raw[hw + i]);
        let b = to_u8(raw[2 * hw + i]);
        argb.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
    }
    Ok(PixelMap {
        width: w,
        height: h,
        argb,
    })
}

/// Packs `[1, C, H, W]` latent into `(1, H/2 * W/2, C*4)` and builds Kontext RoPE ids `[1, y, x]`
/// with `index_id` in coordinate slot `0` (`0.0` for generated target, `1.0` for conditioning images).
pub fn pack_latents_with_id(
    latents: &Tensor,
    index_id: f32,
    y_offset: u32,
    x_offset: u32,
) -> DomainResult<(Tensor, Tensor)> {
    let dtype = latents.dtype();
    let dev = latents.device();
    let (bs, c, h, w) = latents
        .dims4()
        .map_err(|e| DomainError::Service(format!("Latents dims4 erreur: {e}")))?;
    let hh = h / 2;
    let ww = w / 2;
    let packed = latents
        .reshape((bs, c, hh, 2, ww, 2))
        .and_then(|t| t.permute((0, 2, 4, 1, 3, 5)))
        .and_then(|t| t.reshape((bs, hh * ww, c * 4)))
        .map_err(|e| DomainError::Service(format!("Pack latents erreur: {e}")))?;

    let idx_plane = Tensor::full(index_id, (hh, ww), dev)
        .map_err(|e| DomainError::Service(format!("RoPE index plane: {e}")))?;
    let y_plane = Tensor::arange(y_offset, y_offset + hh as u32, dev)
        .and_then(|t| t.to_dtype(dtype))
        .and_then(|t| t.reshape(((), 1)))
        .and_then(|t| t.broadcast_as((hh, ww)))
        .map_err(|e| DomainError::Service(format!("RoPE y plane: {e}")))?;
    let x_plane = Tensor::arange(x_offset, x_offset + ww as u32, dev)
        .and_then(|t| t.to_dtype(dtype))
        .and_then(|t| t.reshape((1, ())) )
        .and_then(|t| t.broadcast_as((hh, ww)))
        .map_err(|e| DomainError::Service(format!("RoPE x plane: {e}")))?;

    let ids = Tensor::stack(&[idx_plane, y_plane, x_plane], 2)
        .and_then(|t| t.to_dtype(dtype))
        .and_then(|t| t.reshape((1, hh * ww, 3)))
        .and_then(|t| t.repeat((bs, 1, 1)))
        .map_err(|e| DomainError::Service(format!("RoPE stack ids: {e}")))?;

    Ok((packed, ids))
}

fn encode_clip_pooled(weights: &ResolvedWeights, prompt: &str, dev: &Device) -> DomainResult<Tensor> {
    let tokenizer = Tokenizer::from_file(&weights.clip_tokenizer)
        .map_err(|e| DomainError::Service(format!("Tokenizer CLIP illisible: {e}")))?;
    let enc = tokenizer
        .encode(prompt, true)
        .map_err(|e| DomainError::Service(format!("Tokenisation CLIP erreur: {e}")))?;
    let mut ids: Vec<u32> = enc.get_ids().iter().copied().take(77).collect();
    let eos_pos = ids.len().saturating_sub(1);
    while ids.len() < 77 {
        ids.push(49407);
    }
    let input_ids = Tensor::from_slice(&ids, (1, 77), dev)
        .map_err(|e| DomainError::Service(format!("CLIP input tensor: {e}")))?;

    let bytes = std::fs::read(&weights.clip_weights)
        .map_err(|e| DomainError::Service(format!("Lecture CLIP poids: {e}")))?;
    let vb = VarBuilder::from_buffered_safetensors(bytes, DType::F32, dev)
        .map_err(|e| DomainError::Service(format!("VarBuilder CLIP: {e}")))?;
    let cfg = clip::Config::v1_5();
    let model = clip::ClipTextTransformer::new(vb, &cfg)
        .map_err(|e| DomainError::Service(format!("Chargement CLIP-L: {e}")))?;
    let seq = model
        .forward_with_mask(&input_ids, eos_pos)
        .map_err(|e| DomainError::Service(format!("Inférence CLIP-L: {e}")))?;
    seq.i((0, eos_pos))
        .and_then(|t| t.unsqueeze(0))
        .map_err(|e| DomainError::Service(format!("Pooling CLIP-L: {e}")))
}

/// Maps a llama.cpp-style T5 encoder tensor name (as produced by `city96/t5-v1_1-xxl-encoder-gguf`)
/// to the HuggingFace naming expected by [`quantized_t5::T5EncoderModel`].
pub fn llama_t5_name_to_hf(name: &str) -> Option<String> {
    match name {
        "token_embd.weight" => return Some("shared.weight".to_string()),
        "enc.output_norm.weight" => return Some("encoder.final_layer_norm.weight".to_string()),
        _ => {}
    }
    let rest = name.strip_prefix("enc.blk.")?;
    let (idx, suffix) = rest.split_once('.')?;
    let idx: usize = idx.parse().ok()?;
    let mapped = match suffix {
        "attn_q.weight" => "layer.0.SelfAttention.q.weight",
        "attn_k.weight" => "layer.0.SelfAttention.k.weight",
        "attn_v.weight" => "layer.0.SelfAttention.v.weight",
        "attn_o.weight" => "layer.0.SelfAttention.o.weight",
        "attn_rel_b.weight" => "layer.0.SelfAttention.relative_attention_bias.weight",
        "attn_norm.weight" => "layer.0.layer_norm.weight",
        "ffn_gate.weight" => "layer.1.DenseReluDense.wi_0.weight",
        "ffn_up.weight" => "layer.1.DenseReluDense.wi_1.weight",
        "ffn_down.weight" => "layer.1.DenseReluDense.wo.weight",
        "ffn_norm.weight" => "layer.1.layer_norm.weight",
        _ => return None,
    };
    Some(format!("encoder.block.{idx}.{mapped}"))
}

/// Returns a T5 GGUF path loadable by candle. Files using llama.cpp tensor names are converted
/// once into a sibling `*.candle.gguf` (HuggingFace names, same quantization), reused afterwards.
fn candle_compatible_t5(path: &Path) -> DomainResult<PathBuf> {
    let err = |ctx: &str, e: &dyn std::fmt::Display| DomainError::Service(format!("{ctx}: {e}"));
    let mut file = std::fs::File::open(path).map_err(|e| err("Ouverture GGUF T5", &e))?;
    let content = gguf_file::Content::read(&mut file).map_err(|e| err("Lecture GGUF T5", &e))?;
    if content.tensor_infos.contains_key("shared.weight") {
        return Ok(path.to_path_buf());
    }

    let converted = path.with_extension("candle.gguf");
    if converted.is_file() {
        return Ok(converted);
    }

    let mut tensors = Vec::with_capacity(content.tensor_infos.len());
    for name in content.tensor_infos.keys() {
        let hf = llama_t5_name_to_hf(name).ok_or_else(|| {
            DomainError::Service(format!("Tenseur T5 GGUF inattendu : {name}"))
        })?;
        let qt = content
            .tensor(&mut file, name, &Device::Cpu)
            .map_err(|e| err("Lecture tenseur T5", &e))?;
        tensors.push((hf, qt));
    }
    let refs: Vec<(&str, &QTensor)> = tensors.iter().map(|(n, t)| (n.as_str(), t)).collect();

    let tmp = path.with_extension("candle.gguf.part");
    {
        let out = std::fs::File::create(&tmp).map_err(|e| err("Création GGUF T5 converti", &e))?;
        let mut w = std::io::BufWriter::new(out);
        gguf_file::write(&mut w, &[], &refs).map_err(|e| err("Écriture GGUF T5 converti", &e))?;
        w.flush().map_err(|e| err("Écriture GGUF T5 converti", &e))?;
    }
    std::fs::rename(&tmp, &converted).map_err(|e| err("Finalisation GGUF T5 converti", &e))?;
    Ok(converted)
}

fn encode_t5_tokens(weights: &ResolvedWeights, prompt: &str, dev: &Device) -> DomainResult<Tensor> {
    let tokenizer = Tokenizer::from_file(&weights.t5_tokenizer)
        .map_err(|e| DomainError::Service(format!("Tokenizer T5 illisible: {e}")))?;
    let enc = tokenizer
        .encode(prompt, true)
        .map_err(|e| DomainError::Service(format!("Tokenisation T5 erreur: {e}")))?;
    let mut ids: Vec<u32> = enc.get_ids().iter().copied().take(256).collect();
    while ids.len() < 256 {
        ids.push(0);
    }
    let input_ids = Tensor::from_slice(&ids, (1, 256), dev)
        .map_err(|e| DomainError::Service(format!("T5 input tensor: {e}")))?;

    let cfg: quantized_t5::Config = serde_json::from_str(T5_XXL_CONFIG_JSON)
        .map_err(|e| DomainError::Service(format!("Config T5 invalide: {e}")))?;
    let t5_path = candle_compatible_t5(&weights.t5_weights)?;
    let vb = QVarBuilder::from_gguf(&t5_path, dev)
        .map_err(|e| DomainError::Service(format!("Chargement GGUF T5: {e}")))?;
    let mut model = quantized_t5::T5EncoderModel::load(vb, &cfg)
        .map_err(|e| DomainError::Service(format!("Construction T5-XXL: {e}")))?;
    model
        .forward(&input_ids)
        .map_err(|e| DomainError::Service(format!("Inférence T5-XXL: {e}")))
}

fn load_vae(weights: &ResolvedWeights, dev: &Device) -> DomainResult<flux::autoencoder::AutoEncoder> {
    let bytes = std::fs::read(&weights.vae)
        .map_err(|e| DomainError::Service(format!("Lecture VAE: {e}")))?;
    let vb = VarBuilder::from_buffered_safetensors(bytes, DType::F32, dev)
        .map_err(|e| DomainError::Service(format!("VarBuilder VAE: {e}")))?;
    flux::autoencoder::AutoEncoder::new(&flux::autoencoder::Config::dev(), vb)
        .map_err(|e| DomainError::Service(format!("Chargement VAE Flux: {e}")))
}

/// Runs sequential 4-phase pure-Rust `FLUX.1-Kontext` image-to-image + reference diffusion.
pub fn run_flux_kontext(
    weights: &ResolvedWeights,
    req: &NativeGenerationRequest,
) -> DomainResult<PixelMap> {
    run_flux_kontext_with_progress(weights, req, None)
}

/// Runs `FLUX.1-Kontext` with live stage/step percentage reporting `(pct, message)`.
pub fn run_flux_kontext_with_progress(
    weights: &ResolvedWeights,
    req: &NativeGenerationRequest,
    on_progress: Option<&(dyn Fn(u8, String) + Send + Sync)>,
) -> DomainResult<PixelMap> {
    let report = |pct: u8, msg: String| {
        if let Some(cb) = on_progress {
            cb(pct, msg);
        }
    };

    let (dev, dev_label) = select_device();
    let (w, h) = target_dimensions(req.unpainted.width, req.unpainted.height, req.max_edge);

    // Phase 1: Text encoding, dropping encoders immediately afterwards to spare unified RAM.
    report(5, format!("1/4 · Encodage texte CLIP & T5-XXL ({dev_label})…"));
    let clip_emb = encode_clip_pooled(weights, &req.prompt, &dev)?;
    let t5_emb = encode_t5_tokens(weights, &req.prompt, &dev)?;

    // Phase 2: Encode unpainted miniature + optional reference via Flux VAE, then drop VAE until decode.
    report(18, "2/4 · Encodage VAE de la figurine et des références…".to_string());
    let vae = load_vae(weights, &dev)?;
    let mini_tensor = pixel_map_to_nchw(&req.unpainted, w, h, &dev)?;
    let mini_latents = vae
        .encode(&mini_tensor)
        .map_err(|e| DomainError::Service(format!("Encodage VAE figurine: {e}")))?;
    let (mini_tokens, mini_ids) = pack_latents_with_id(&mini_latents, 1.0, 0, 0)?;

    let ref_cond = if let Some(ref ref_map) = req.reference {
        let ref_tensor = pixel_map_to_nchw(ref_map, w, h, &dev)?;
        let ref_latents = vae
            .encode(&ref_tensor)
            .map_err(|e| DomainError::Service(format!("Encodage VAE référence: {e}")))?;
        let w_offset = (w.div_ceil(16)) as u32;
        Some(pack_latents_with_id(&ref_latents, 1.0, 0, w_offset)?)
    } else {
        None
    };
    drop(vae);

    // Phase 3: Quantized GGUF FLUX DiT denoising loop, then drop DiT before decoding.
    report(25, "3/4 · Chargement GGUF FLUX.1-Kontext…".to_string());
    let _ = req.seed;
    let noise = flux::sampling::get_noise(1, h, w, &dev)
        .map_err(|e| DomainError::Service(format!("Initialisation bruit Flux: {e}")))?;
    let state = flux::sampling::State::new(&t5_emb, &clip_emb, &noise)
        .map_err(|e| DomainError::Service(format!("State Flux: {e}")))?;

    let noise_seq_len = state.img.dim(1).map_err(|e| DomainError::Service(e.to_string()))?;
    let mut cond_img_parts = Vec::new();
    let mut cond_id_parts = Vec::new();
    cond_img_parts.push(mini_tokens);
    cond_id_parts.push(mini_ids);
    if let Some((rtok, rids)) = ref_cond {
        cond_img_parts.push(rtok);
        cond_id_parts.push(rids);
    }
    let cond_imgs = Tensor::cat(&cond_img_parts, 1)
        .map_err(|e| DomainError::Service(format!("Concat condition latents: {e}")))?;
    let cond_ids = Tensor::cat(&cond_id_parts, 1)
        .map_err(|e| DomainError::Service(format!("Concat condition ids: {e}")))?;

    let dit_vb = QVarBuilder::from_gguf(&weights.dit, &dev)
        .map_err(|e| DomainError::Service(format!("Chargement GGUF Flux DiT: {e}")))?;
    let dit = flux::quantized_model::Flux::new(&flux::model::Config::dev(), dit_vb)
        .map_err(|e| DomainError::Service(format!("Initialisation Flux DiT: {e}")))?;

    let total_steps = req.steps.max(4);
    let timesteps = flux::sampling::get_schedule(
        total_steps,
        Some((noise_seq_len, 0.5, 1.15)),
    );
    let mut img = state.img;
    let guidance = Tensor::full(req.guidance as f32, 1, &dev)
        .map_err(|e| DomainError::Service(e.to_string()))?;
    let img_ids_full = Tensor::cat(&[&state.img_ids, &cond_ids], 1)
        .map_err(|e| DomainError::Service(e.to_string()))?;

    for (step_idx, window) in timesteps.windows(2).enumerate() {
        let [t_curr, t_prev] = window else {
            continue;
        };
        let pct = 28 + (((step_idx + 1) * 62) / total_steps) as u8;
        report(
            pct.min(90),
            format!("3/4 · Débruitage {dev_label} — étape {} / {total_steps}…", step_idx + 1),
        );
        let t_vec = Tensor::full(*t_curr as f32, 1, &dev)
            .map_err(|e| DomainError::Service(e.to_string()))?;
        let img_full = Tensor::cat(&[&img, &cond_imgs], 1)
            .map_err(|e| DomainError::Service(e.to_string()))?;
        let out = dit
            .forward(
                &img_full,
                &img_ids_full,
                &state.txt,
                &state.txt_ids,
                &t_vec,
                &state.vec,
                Some(&guidance),
            )
            .map_err(|e| DomainError::Service(format!("Step Flux DiT: {e}")))?;
        let pred = out
            .narrow(1, 0, noise_seq_len)
            .map_err(|e| DomainError::Service(e.to_string()))?;
        img = (img + pred * (t_prev - t_curr))
            .map_err(|e| DomainError::Service(e.to_string()))?;
    }
    drop(dit);

    // Phase 4: Decode final denoised latents back into ARGB PixelMap.
    report(94, "4/4 · Décodage VAE de l'image finale…".to_string());
    let vae = load_vae(weights, &dev)?;
    let unpacked = flux::sampling::unpack(&img, h, w)
        .map_err(|e| DomainError::Service(format!("Unpack Flux: {e}")))?;
    let decoded = vae
        .decode(&unpacked)
        .map_err(|e| DomainError::Service(format!("Decode VAE Flux: {e}")))?;
    nchw_to_pixel_map(&decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_map_tensor_roundtrip_preserves_dimensions_and_colors() {
        let pm = PixelMap {
            width: 32,
            height: 32,
            argb: vec![0xFF20_80D0; 32 * 32],
        };
        let tensor = pixel_map_to_nchw(&pm, 32, 32, &Device::Cpu).expect("to tensor");
        assert_eq!(tensor.dims(), &[1, 3, 32, 32]);
        let back = nchw_to_pixel_map(&tensor).expect("back");
        assert_eq!(back.width, 32);
        assert_eq!(back.height, 32);
        assert_eq!(back.argb[0], 0xFF20_80D0);
    }

    #[test]
    fn kontext_rope_ids_assign_index_zero_for_noise_and_one_for_conditions() {
        let latent = Tensor::zeros((1, 16, 8, 8), DType::F32, &Device::Cpu).expect("latent");
        let (packed, ids) = pack_latents_with_id(&latent, 1.0, 0, 4).expect("pack");
        assert_eq!(packed.dims(), &[1, 16, 64]);
        assert_eq!(ids.dims(), &[1, 16, 3]);
        let first = ids.i((0, 0)).expect("row").to_vec1::<f32>().expect("vec");
        assert_eq!(first, vec![1.0, 0.0, 4.0]);
    }

    #[test]
    fn llama_cpp_t5_names_map_to_huggingface_layout() {
        assert_eq!(llama_t5_name_to_hf("token_embd.weight").as_deref(), Some("shared.weight"));
        assert_eq!(
            llama_t5_name_to_hf("enc.output_norm.weight").as_deref(),
            Some("encoder.final_layer_norm.weight")
        );
        assert_eq!(
            llama_t5_name_to_hf("enc.blk.0.attn_rel_b.weight").as_deref(),
            Some("encoder.block.0.layer.0.SelfAttention.relative_attention_bias.weight")
        );
        assert_eq!(
            llama_t5_name_to_hf("enc.blk.23.ffn_gate.weight").as_deref(),
            Some("encoder.block.23.layer.1.DenseReluDense.wi_0.weight")
        );
        assert_eq!(llama_t5_name_to_hf("dec.blk.0.attn_q.weight"), None);
    }

    #[test]
    fn embedded_t5_xxl_config_deserializes_cleanly() {
        let cfg: quantized_t5::Config =
            serde_json::from_str(T5_XXL_CONFIG_JSON).expect("t5 config deserialize");
        assert_eq!(cfg.pad_token_id, 0);
        assert_eq!(cfg.eos_token_id, 1);
    }
}
