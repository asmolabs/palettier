use crate::engine::ImageAttachment;
use crate::settings::{AiProvider, AiSettingsStore, validate_service_url};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use palettier_diffusion::{
    NativeGenerationRequest, NativeModelPreset, effective_models_dir, resolve_weights,
    run_flux_kontext_with_progress,
};
use palettier_domain::color::Rgb;
use palettier_domain::colorizer::{
    SchemeZone, describe_color_en, extract_reference_colors, zone_name_en,
};
use palettier_domain::error::{DomainError, DomainResult};
use palettier_domain::i18n::Locale;
use palettier_domain::image::PixelMap;
use palettier_domain::paint::Paint;
use palettier_domain::port::SettingsRepository;
use reqwest::{Body, Client};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FLUX_KONTEXT_WORKFLOW: &str =
    include_str!("../../../packaging/comfyui/flux_kontext_api.json");
const SDXL_CONTROLNET_WORKFLOW: &str =
    include_str!("../../../packaging/comfyui/sdxl_controlnet_ipadapter_api.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ImageGenBackend {
    #[default]
    NativeRust,
    ComfyUi,
    GeminiImage,
}

impl ImageGenBackend {
    pub const ALL: [Self; 3] = [Self::NativeRust, Self::ComfyUi, Self::GeminiImage];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NativeRust => "NATIVE_RUST",
            Self::ComfyUi => "COMFY_UI",
            Self::GeminiImage => "GEMINI_IMAGE",
        }
    }

    pub fn label(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::NativeRust, Locale::Fr) => "Moteur Rust natif (candle Metal · pur Rust)",
            (Self::NativeRust, Locale::En) => "Native Rust engine (candle Metal · pure Rust)",
            (Self::ComfyUi, Locale::Fr) => "ComfyUI (Docker / LAN · gratuit)",
            (Self::ComfyUi, Locale::En) => "ComfyUI (Docker / LAN · free)",
            (Self::GeminiImage, Locale::Fr) => "Gemini Image (API Google Gemini)",
            (Self::GeminiImage, Locale::En) => "Gemini Image (Google Gemini API)",
        }
    }
}

impl FromStr for ImageGenBackend {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "NATIVE_RUST" => Ok(Self::NativeRust),
            "COMFY_UI" => Ok(Self::ComfyUi),
            "GEMINI_IMAGE" => Ok(Self::GeminiImage),
            other => Err(DomainError::InvalidArgument(format!(
                "Moteur de génération d'image inconnu: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ComfyWorkflowProfile {
    #[default]
    FluxKontext,
    SdxlControlNet,
    Custom,
}

impl ComfyWorkflowProfile {
    pub const ALL: [Self; 3] = [Self::FluxKontext, Self::SdxlControlNet, Self::Custom];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::FluxKontext => "FLUX_KONTEXT",
            Self::SdxlControlNet => "SDXL_CONTROLNET",
            Self::Custom => "CUSTOM",
        }
    }

    pub fn label(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::FluxKontext, Locale::Fr) => "FLUX.1 Kontext (24–32 Go · qualité max)",
            (Self::FluxKontext, Locale::En) => "FLUX.1 Kontext (24–32 GB · highest fidelity)",
            (Self::SdxlControlNet, Locale::Fr) => "SDXL + ControlNet + IP-Adapter (rapide)",
            (Self::SdxlControlNet, Locale::En) => "SDXL + ControlNet + IP-Adapter (fast)",
            (Self::Custom, Locale::Fr) => "Workflow API JSON personnalisé…",
            (Self::Custom, Locale::En) => "Custom ComfyUI API JSON workflow…",
        }
    }
}

impl FromStr for ComfyWorkflowProfile {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "FLUX_KONTEXT" => Ok(Self::FluxKontext),
            "SDXL_CONTROLNET" => Ok(Self::SdxlControlNet),
            "CUSTOM" => Ok(Self::Custom),
            other => Err(DomainError::InvalidArgument(format!(
                "Profil workflow ComfyUI inconnu: {other}"
            ))),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ImageGenSettings {
    pub backend: ImageGenBackend,
    pub native_preset: NativeModelPreset,
    pub native_models_dir: String,
    pub hf_token: String,
    pub comfy_url: String,
    pub comfy_profile: ComfyWorkflowProfile,
    pub custom_workflow_json: String,
    pub gemini_model: String,
}

impl std::fmt::Debug for ImageGenSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageGenSettings")
            .field("backend", &self.backend)
            .field("native_preset", &self.native_preset)
            .field("native_models_dir", &self.native_models_dir)
            .field("hf_token", &"[REDACTED]")
            .field("comfy_url", &self.comfy_url)
            .field("comfy_profile", &self.comfy_profile)
            .field("gemini_model", &self.gemini_model)
            .finish()
    }
}

impl Default for ImageGenSettings {
    fn default() -> Self {
        Self {
            backend: ImageGenBackend::NativeRust,
            native_preset: NativeModelPreset::default(),
            native_models_dir: String::new(),
            hf_token: String::new(),
            comfy_url: "http://127.0.0.1:8188".to_string(),
            comfy_profile: ComfyWorkflowProfile::FluxKontext,
            custom_workflow_json: String::new(),
            gemini_model: "gemini-2.5-flash-image".to_string(),
        }
    }
}

impl ImageGenSettings {
    pub fn validated_comfy_url(&self) -> DomainResult<String> {
        validate_service_url(&self.comfy_url, false)
    }
}

pub struct ImageGenSettingsStore {
    repository: Arc<dyn SettingsRepository>,
}

impl ImageGenSettingsStore {
    const KEY_BACKEND: &'static str = "ai.image_gen.backend";
    const KEY_NATIVE_PRESET: &'static str = "ai.image_gen.native_preset";
    const KEY_NATIVE_DIR: &'static str = "ai.image_gen.native_models_dir";
    const KEY_HF_TOKEN: &'static str = "ai.image_gen.hf_token";
    const KEY_COMFY_URL: &'static str = "ai.image_gen.comfy_url";
    const KEY_COMFY_PROFILE: &'static str = "ai.image_gen.comfy_profile";
    const KEY_CUSTOM_WORKFLOW: &'static str = "ai.image_gen.custom_workflow";
    const KEY_GEMINI_MODEL: &'static str = "ai.image_gen.gemini_model";

    pub fn new(repository: Arc<dyn SettingsRepository>) -> Self {
        Self { repository }
    }

    pub async fn load(&self) -> DomainResult<ImageGenSettings> {
        let def = ImageGenSettings::default();
        let backend = self
            .repository
            .get(Self::KEY_BACKEND)
            .await?
            .and_then(|s| ImageGenBackend::from_str(&s).ok())
            .unwrap_or(def.backend);
        let native_preset = self
            .repository
            .get(Self::KEY_NATIVE_PRESET)
            .await?
            .and_then(|s| NativeModelPreset::from_str(&s).ok())
            .unwrap_or(def.native_preset);
        let native_models_dir = self
            .repository
            .get(Self::KEY_NATIVE_DIR)
            .await?
            .unwrap_or(def.native_models_dir);
        let hf_token = self
            .repository
            .get(Self::KEY_HF_TOKEN)
            .await?
            .unwrap_or(def.hf_token);
        let comfy_url = self
            .repository
            .get(Self::KEY_COMFY_URL)
            .await?
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(def.comfy_url);
        let comfy_profile = self
            .repository
            .get(Self::KEY_COMFY_PROFILE)
            .await?
            .and_then(|s| ComfyWorkflowProfile::from_str(&s).ok())
            .unwrap_or(def.comfy_profile);
        let custom_workflow_json = self
            .repository
            .get(Self::KEY_CUSTOM_WORKFLOW)
            .await?
            .unwrap_or(def.custom_workflow_json);
        let gemini_model = self
            .repository
            .get(Self::KEY_GEMINI_MODEL)
            .await?
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(def.gemini_model);

        Ok(ImageGenSettings {
            backend,
            native_preset,
            native_models_dir,
            hf_token,
            comfy_url,
            comfy_profile,
            custom_workflow_json,
            gemini_model,
        })
    }

    pub async fn save(&self, settings: &ImageGenSettings) -> DomainResult<()> {
        let _ = settings.validated_comfy_url()?;
        self.repository
            .put(Self::KEY_BACKEND, settings.backend.as_str())
            .await?;
        self.repository
            .put(Self::KEY_NATIVE_PRESET, settings.native_preset.as_str())
            .await?;
        self.repository
            .put(Self::KEY_NATIVE_DIR, settings.native_models_dir.trim())
            .await?;
        let tok = settings.hf_token.trim();
        if tok.is_empty() {
            self.repository.remove(Self::KEY_HF_TOKEN).await?;
        } else {
            self.repository.put(Self::KEY_HF_TOKEN, tok).await?;
        }
        self.repository
            .put(Self::KEY_COMFY_URL, settings.comfy_url.trim())
            .await?;
        self.repository
            .put(Self::KEY_COMFY_PROFILE, settings.comfy_profile.as_str())
            .await?;
        self.repository
            .put(Self::KEY_CUSTOM_WORKFLOW, settings.custom_workflow_json.trim())
            .await?;
        self.repository
            .put(Self::KEY_GEMINI_MODEL, settings.gemini_model.trim())
            .await?;
        Ok(())
    }
}

/// Output from generative image-to-image preview (ComfyUI local or Gemini Image).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedPreview {
    pub pixel_map: PixelMap,
    pub notes: String,
    pub zones: Vec<SchemeZone>,
}

/// Input parameters for [`ImageGenService::generate`] and [`ImageGenService::generate_with_progress`].
#[derive(Debug, Clone, Copy)]
pub struct ImageGenRequest<'a> {
    pub unpainted: &'a PixelMap,
    pub references: &'a [&'a PixelMap],
    pub prompt_text: &'a str,
    pub scheme: &'a [SchemeZone],
    pub palette: &'a [Paint],
    pub constrain_palette: bool,
    pub locale: Locale,
}

/// Hybrid miniature image-to-image renderer (ComfyUI local/Docker & Google Gemini Image).
pub struct ImageGenService {
    client: Client,
    ai_store: Arc<AiSettingsStore>,
    img_store: Arc<ImageGenSettingsStore>,
}

impl ImageGenService {
    pub fn new(
        ai_store: Arc<AiSettingsStore>,
        img_store: Arc<ImageGenSettingsStore>,
    ) -> DomainResult<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|e| DomainError::Service(format!("Impossible d'initialiser HTTP: {e}")))?;
        Ok(Self {
            client,
            ai_store,
            img_store,
        })
    }

    pub async fn check_comfy_status(&self, comfy_url: &str, locale: Locale) -> DomainResult<String> {
        let url = format!("{}/system_stats", validate_service_url(comfy_url, false)?);
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| {
                DomainError::Service(format!(
                    "{} ({url}): {e}",
                    locale.tr("ComfyUI injoignable", "ComfyUI unreachable")
                ))
            })?;
        if !resp.status().is_success() {
            return Err(DomainError::Service(format!("ComfyUI HTTP {}", resp.status())));
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Service(format!("Réponse ComfyUI illisible: {e}")))?;
        let os = body
            .pointer("/system/os")
            .and_then(Value::as_str)
            .unwrap_or("ComfyUI");
        let dev = body
            .pointer("/devices/0/name")
            .and_then(Value::as_str)
            .unwrap_or("ready");
        Ok(format!("{os} · {dev}"))
    }

    pub async fn generate(&self, request: ImageGenRequest<'_>) -> DomainResult<GeneratedPreview> {
        self.generate_with_progress(request, None).await
    }

    /// Renders a painted preview. When `request.scheme` is non-empty, its zones (name + color)
    /// drive the prompt and are returned as-is (already matched to the palette); otherwise the
    /// colors are extracted from the rendered image.
    pub async fn generate_with_progress(
        &self,
        request: ImageGenRequest<'_>,
        progress_tx: Option<tokio::sync::watch::Sender<(Option<u8>, String)>>,
    ) -> DomainResult<GeneratedPreview> {
        let ImageGenRequest {
            unpainted,
            references,
            prompt_text,
            scheme,
            palette,
            constrain_palette,
            locale,
        } = request;
        let emit = |pct: Option<u8>, msg: String| {
            if let Some(ref tx) = progress_tx {
                let _ = tx.send((pct, msg));
            }
        };

        let settings = self.img_store.load().await?;
        let ref_maps: Vec<PixelMap> = references.iter().take(3).map(|&m| m.clone()).collect();
        let ref_swatches = if ref_maps.is_empty() {
            Vec::new()
        } else {
            extract_reference_colors(&ref_maps, 6)
        };
        // FLUX.1-Kontext (native) is not given the reference image: as a second conditioning image it
        // replaces the miniature with the reference subject. Its colors reach the prompt instead.
        let image_sees_reference =
            !ref_maps.is_empty() && settings.backend != ImageGenBackend::NativeRust;
        let prompt = build_image_prompt(prompt_text, &ref_swatches, image_sees_reference, scheme);

        let (pixel_map, notes) = match settings.backend {
            ImageGenBackend::NativeRust => {
                emit(
                    Some(2),
                    locale
                        .tr(
                            "Vérification des poids locaux FLUX.1-Kontext…",
                            "Checking local FLUX.1-Kontext weights…",
                        )
                        .to_string(),
                );
                let dir = effective_models_dir(&settings.native_models_dir);
                let resolved = resolve_weights(&dir, settings.native_preset)?;
                // FLUX needs ~12 GB of unified memory: free what Ollama still holds (it keeps a
                // model resident for minutes after answering, e.g. the scheme analysis).
                self.release_ollama_models().await;
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(42);
                let req = NativeGenerationRequest {
                    unpainted: unpainted.clone(),
                    reference: None,
                    prompt,
                    max_edge: 512,
                    steps: 18,
                    guidance: 2.5,
                    seed,
                };
                let tx_clone = progress_tx.clone();
                let map = tokio::task::spawn_blocking(move || {
                    let cb = tx_clone.as_ref().map(|tx| {
                        let tx = tx.clone();
                        move |pct: u8, stage: String| {
                            let _ = tx.send((Some(pct), stage));
                        }
                    });
                    run_flux_kontext_with_progress(
                        &resolved,
                        &req,
                        cb.as_ref().map(|f| f as &(dyn Fn(u8, String) + Send + Sync)),
                    )
                })
                .await
                .map_err(|e| DomainError::Service(format!("Tâche candle interrompue: {e}")))??;
                let note = locale
                    .tr(
                        "Aperçu peint généré en pur Rust (candle FLUX.1-Kontext) ; palette extraite en recettes Kubelka-Munk.",
                        "Painted preview generated in pure Rust (candle FLUX.1-Kontext); extracted colors matched via Kubelka-Munk.",
                    )
                    .to_string();
                (map, note)
            }
            ImageGenBackend::ComfyUi => {
                emit(
                    None,
                    locale
                        .tr(
                            "Envoi de la scène au workflow ComfyUI et rendu en cours…",
                            "Submitting scene to ComfyUI workflow and rendering…",
                        )
                        .to_string(),
                );
                let map = self
                    .generate_comfy(&settings, unpainted, ref_maps.first(), &prompt, locale)
                    .await?;
                let note = locale
                    .tr(
                        "Aperçu peint généré localement via ComfyUI ; palette extraite en recettes Kubelka-Munk.",
                        "Painted preview generated locally via ComfyUI; extracted colors matched via Kubelka-Munk.",
                    )
                    .to_string();
                (map, note)
            }
            ImageGenBackend::GeminiImage => {
                emit(
                    None,
                    locale
                        .tr(
                            "Génération de l'aperçu réaliste via Gemini Image…",
                            "Generating realistic preview via Gemini Image…",
                        )
                        .to_string(),
                );
                self.generate_gemini(&settings, unpainted, &ref_maps, &prompt, locale)
                    .await?
            }
        };

        emit(
            Some(98),
            locale
                .tr(
                    "Extraction des teintes Kubelka-Munk…",
                    "Extracting Kubelka-Munk color recipes…",
                )
                .to_string(),
        );

        if !scheme.is_empty() {
            return Ok(GeneratedPreview {
                pixel_map,
                notes,
                zones: scheme.to_vec(),
            });
        }

        let colors = extract_reference_colors(std::slice::from_ref(&pixel_map), 6);
        let source_name = match (settings.backend, locale) {
            (ImageGenBackend::NativeRust, Locale::Fr) => "Rendu Rust (candle)",
            (ImageGenBackend::NativeRust, Locale::En) => "Rust Render (candle)",
            (ImageGenBackend::ComfyUi, Locale::Fr) => "Rendu ComfyUI",
            (ImageGenBackend::ComfyUi, Locale::En) => "ComfyUI Render",
            (ImageGenBackend::GeminiImage, _) => "Gemini Image",
        };
        let zones = colors
            .into_iter()
            .enumerate()
            .filter_map(|(idx, c)| {
                let id = u8::try_from(idx + 1).ok()?;
                let mut z = SchemeZone {
                    id,
                    name: format!("{} {id}", locale.tr("Teinte", "Tone")),
                    raw_hex: c.to_hex(),
                    color_hex: c.to_hex(),
                    source: source_name.to_string(),
                    mix: None,
                };
                z.resolve_with_palette(palette, constrain_palette);
                Some(z)
            })
            .collect();

        Ok(GeneratedPreview {
            pixel_map,
            notes,
            zones,
        })
    }

    /// Best effort: asks the local Ollama server to unload every resident model (`keep_alive: 0`).
    async fn release_ollama_models(&self) {
        let Ok(cfg) = self.ai_store.load_for(AiProvider::Ollama).await else {
            return;
        };
        let Ok(base_url) = cfg.validated_base_url() else {
            return;
        };
        let quick = Duration::from_secs(3);
        let Ok(resp) = self.client.get(format!("{base_url}/api/ps")).timeout(quick).send().await
        else {
            return; // Ollama not running: nothing to free.
        };
        let Ok(body) = resp.json::<Value>().await else {
            return;
        };
        for name in ollama_resident_models(&body) {
            let _ = self
                .client
                .post(format!("{base_url}/api/generate"))
                .timeout(Duration::from_secs(20))
                .json(&json!({ "model": name, "keep_alive": 0 }))
                .send()
                .await;
        }
    }

    async fn generate_gemini(
        &self,
        settings: &ImageGenSettings,
        unpainted: &PixelMap,
        references: &[PixelMap],
        prompt: &str,
        locale: Locale,
    ) -> DomainResult<(PixelMap, String)> {
        let gem_cfg = self.ai_store.load_for(AiProvider::Gemini).await?;
        let api_key = gem_cfg.api_key_str().trim().to_string();
        if api_key.is_empty() {
            return Err(DomainError::InvalidArgument(
                locale
                    .tr(
                        "Clé API Gemini manquante : renseignez-la dans Paramètres → Google Gemini.",
                        "Gemini API key missing: set it in Settings → Google Gemini.",
                    )
                    .to_string(),
            ));
        }
        let base_url = gem_cfg.validated_base_url()?;
        let model = if settings.gemini_model.trim().is_empty() {
            "gemini-2.5-flash-image"
        } else {
            settings.gemini_model.trim()
        };
        let url = format!("{base_url}/v1beta/models/{model}:generateContent");

        let mut parts = vec![json!({ "text": prompt })];
        let mini_png = palettier_image::encode_png(unpainted)?;
        parts.push(inline_part(ImageAttachment::new(mini_png, "image/png")));
        for rmap in references {
            let rpng = palettier_image::encode_png(rmap)?;
            parts.push(inline_part(ImageAttachment::new(rpng, "image/png")));
        }

        let payload = json!({
            "contents": [{ "role": "user", "parts": parts }],
            "generationConfig": {
                "responseModalities": ["IMAGE", "TEXT"],
                "temperature": 0.4
            }
        });

        let resp = self
            .client
            .post(&url)
            .header("x-goog-api-key", api_key)
            .json(&payload)
            .send()
            .await
            .map_err(|e| DomainError::Service(format!("Gemini Image injoignable: {e}")))?;

        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Service(format!("Réponse Gemini Image illisible: {e}")))?;

        if !status.is_success() {
            let msg = body
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("Erreur Gemini Image");
            return Err(DomainError::Service(format!(
                "Gemini Image ({status}): {msg}"
            )));
        }

        parse_gemini_image_response(&body)
    }

    async fn generate_comfy(
        &self,
        settings: &ImageGenSettings,
        unpainted: &PixelMap,
        reference: Option<&PixelMap>,
        prompt: &str,
        locale: Locale,
    ) -> DomainResult<PixelMap> {
        let base_url = settings.validated_comfy_url()?;
        let _ = self.check_comfy_status(&base_url, locale).await?;

        let mini_png = palettier_image::encode_png(unpainted)?;
        let mini_name = self
            .upload_comfy_image(&base_url, "palettier_mini.png", mini_png)
            .await?;

        let ref_name = if let Some(ref_map) = reference {
            let ref_png = palettier_image::encode_png(ref_map)?;
            Some(
                self.upload_comfy_image(&base_url, "palettier_ref.png", ref_png)
                    .await?,
            )
        } else {
            None
        };

        let raw_workflow = match settings.comfy_profile {
            ComfyWorkflowProfile::FluxKontext => FLUX_KONTEXT_WORKFLOW,
            ComfyWorkflowProfile::SdxlControlNet => SDXL_CONTROLNET_WORKFLOW,
            ComfyWorkflowProfile::Custom => {
                if settings.custom_workflow_json.trim().is_empty() {
                    return Err(DomainError::InvalidArgument(
                        locale
                            .tr(
                                "Aucun workflow JSON personnalisé configuré dans Paramètres.",
                                "No custom ComfyUI workflow JSON configured in Settings.",
                            )
                            .to_string(),
                    ));
                }
                settings.custom_workflow_json.as_str()
            }
        };

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(42);
        let negative = "blurry, deformed sculpt, extra limbs, distorted face, text watermark, changed pose";
        let bound = bind_comfy_workflow(
            raw_workflow,
            &mini_name,
            ref_name.as_deref(),
            prompt,
            negative,
            seed,
        )?;

        let submit_url = format!("{base_url}/prompt");
        let submit_resp = self
            .client
            .post(&submit_url)
            .json(&json!({ "prompt": bound }))
            .send()
            .await
            .map_err(|e| DomainError::Service(format!("ComfyUI /prompt erreur: {e}")))?;
        let submit_status = submit_resp.status();
        let submit_body: Value = submit_resp
            .json()
            .await
            .map_err(|e| DomainError::Service(format!("ComfyUI /prompt illisible: {e}")))?;
        if !submit_status.is_success() {
            return Err(DomainError::Service(format!(
                "ComfyUI ({submit_status}): {}",
                describe_comfy_submit_error(&submit_body)
            )));
        }

        let prompt_id = submit_body
            .get("prompt_id")
            .and_then(Value::as_str)
            .ok_or_else(|| DomainError::Service("ComfyUI n'a pas renvoyé de prompt_id.".to_string()))?
            .to_string();

        // CPU-only ComfyUI (Docker on macOS) can need several minutes per image.
        let history_url = format!("{base_url}/history/{prompt_id}");
        for _ in 0..COMFY_MAX_WAIT_SECS {
            tokio::time::sleep(Duration::from_millis(1000)).await;
            let Ok(resp) = self.client.get(&history_url).send().await else {
                continue;
            };
            let Ok(hist) = resp.json::<Value>().await else {
                continue;
            };
            let Some(entry) = hist.get(&prompt_id) else {
                continue;
            };
            if let Some(err) = comfy_execution_error(entry) {
                return Err(DomainError::Service(format!("ComfyUI: {err}")));
            }
            if let Some(img_obj) = pick_comfy_output_image(entry)
                && let Some(filename) = img_obj.get("filename").and_then(Value::as_str)
            {
                let subfolder = img_obj
                    .get("subfolder")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let kind = img_obj
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("output");
                let bytes = self
                    .client
                    .get(format!("{base_url}/view"))
                    .query(&[("filename", filename), ("subfolder", subfolder), ("type", kind)])
                    .send()
                    .await
                    .map_err(|e| DomainError::Service(format!("Téléchargement ComfyUI: {e}")))?
                    .bytes()
                    .await
                    .map_err(|e| DomainError::Service(format!("Lecture image ComfyUI: {e}")))?;
                return palettier_image::decode_resized(&bytes, 720);
            }
        }

        Err(DomainError::Service(
            locale
                .tr(
                    "ComfyUI a expiré (vérifiez la console ComfyUI : un modèle du workflow manque peut-être).",
                    "ComfyUI timed out (check ComfyUI logs: a checkpoint or ControlNet file may be missing).",
                )
                .to_string(),
        ))
    }

    async fn upload_comfy_image(
        &self,
        base_url: &str,
        filename: &str,
        png_bytes: Vec<u8>,
    ) -> DomainResult<String> {
        let boundary = "palettierFormBoundary7d9e4f";
        let mut body = Vec::with_capacity(png_bytes.len() + 256);
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&png_bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let resp = self
            .client
            .post(format!("{base_url}/upload/image"))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .send()
            .await
            .map_err(|e| DomainError::Service(format!("Upload ComfyUI impossible: {e}")))?;

        let status = resp.status();
        let json_body: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Service(format!("Réponse upload ComfyUI illisible: {e}")))?;
        if !status.is_success() {
            return Err(DomainError::Service(format!(
                "Upload ComfyUI ({status})"
            )));
        }
        Ok(json_body
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(filename)
            .to_string())
    }
}

/// Names of the models an Ollama `/api/ps` response reports as loaded.
fn ollama_resident_models(body: &Value) -> Vec<String> {
    body.get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("name").or_else(|| m.get("model")).and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// Maximum time (seconds) to wait for a ComfyUI job; CPU-only Docker renders take minutes.
const COMFY_MAX_WAIT_SECS: u32 = 15 * 60;

/// Flattens a ComfyUI `/prompt` rejection (`error` object + per-node `node_errors`) into one line.
fn describe_comfy_submit_error(body: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    match body.get("error") {
        Some(Value::String(s)) => parts.push(s.clone()),
        Some(obj) => {
            let msg = obj.get("message").and_then(Value::as_str).unwrap_or("");
            let det = obj.get("details").and_then(Value::as_str).unwrap_or("");
            parts.push(format!("{msg} {det}").trim().to_string());
        }
        None => {}
    }
    if let Some(nodes) = body.get("node_errors").and_then(Value::as_object) {
        for (id, node) in nodes {
            let class = node.get("class_type").and_then(Value::as_str).unwrap_or("?");
            for e in node.get("errors").and_then(Value::as_array).into_iter().flatten() {
                let det = e
                    .get("details")
                    .or_else(|| e.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                parts.push(format!("nœud {id} ({class}) : {det}"));
            }
        }
    }
    parts.retain(|p| !p.is_empty());
    if parts.is_empty() {
        "Workflow ComfyUI refusé (vérifiez vos modèles et nœuds personnalisés installés)".to_string()
    } else {
        parts.join(" · ")
    }
}

/// Returns the error message of a finished-but-failed ComfyUI history entry.
fn comfy_execution_error(entry: &Value) -> Option<String> {
    let status = entry.get("status")?;
    if status.get("status_str").and_then(Value::as_str) != Some("error") {
        return None;
    }
    let detail = status
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .find(|m| m.first().and_then(Value::as_str) == Some("execution_error"))
        .and_then(|m| m.get(1))
        .map(|d| {
            let node = d.get("node_type").and_then(Value::as_str).unwrap_or("?");
            let msg = d.get("exception_message").and_then(Value::as_str).unwrap_or("");
            format!("{node} : {}", msg.trim())
        });
    Some(detail.unwrap_or_else(|| "échec d'exécution du workflow".to_string()))
}

/// Picks the final image of a ComfyUI history entry, preferring `SaveImage` outputs (`type: output`)
/// over previews (`type: temp`, e.g. a Canny preview node).
fn pick_comfy_output_image(entry: &Value) -> Option<&Value> {
    let outputs = entry.get("outputs")?.as_object()?;
    let images = || {
        outputs
            .values()
            .filter_map(|o| o.get("images").and_then(Value::as_array))
            .flatten()
    };
    images()
        .find(|img| img.get("type").and_then(Value::as_str) == Some("output"))
        .or_else(|| images().next())
}

fn inline_part(att: ImageAttachment) -> Value {
    json!({
        "inline_data": {
            "mime_type": att.mime_type,
            "data": att.base64_encoded(),
        }
    })
}

pub fn parse_gemini_image_response(body: &Value) -> DomainResult<(PixelMap, String)> {
    let parts = body
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DomainError::Service("Gemini Image n'a renvoyé aucun contenu.".to_string())
        })?;

    let mut note = String::new();
    let mut img_b64: Option<&str> = None;

    for p in parts {
        if let Some(t) = p.get("text").and_then(Value::as_str)
            && !t.trim().is_empty()
        {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(t.trim());
        }
        if img_b64.is_none() {
            img_b64 = p
                .pointer("/inlineData/data")
                .or_else(|| p.pointer("/inline_data/data"))
                .and_then(Value::as_str);
        }
    }

    let b64 = img_b64.ok_or_else(|| {
        DomainError::Service(
            "Gemini a répondu uniquement en texte sans générer d'image (vérifiez le modèle sélectionné, ex. gemini-2.5-flash-image).".to_string(),
        )
    })?;
    let bytes = BASE64
        .decode(b64)
        .map_err(|e| DomainError::Service(format!("Base64 image Gemini invalide: {e}")))?;
    let map = palettier_image::decode_resized(&bytes, 720)?;
    Ok((map, note))
}

pub fn bind_comfy_workflow(
    raw_json: &str,
    unpainted_name: &str,
    ref_name: Option<&str>,
    prompt: &str,
    negative_prompt: &str,
    seed: u64,
) -> DomainResult<Value> {
    let mut root: Value = serde_json::from_str(raw_json).map_err(|e| {
        DomainError::InvalidArgument(format!("Workflow ComfyUI JSON invalide: {e}"))
    })?;
    let ref_fallback = ref_name.unwrap_or(unpainted_name);

    let mut had_placeholders = false;
    replace_placeholders_in_value(
        &mut root,
        unpainted_name,
        ref_fallback,
        prompt,
        negative_prompt,
        seed,
        &mut had_placeholders,
    );

    if !had_placeholders
        && let Some(nodes) = root.as_object_mut()
    {
        let mut load_idx = 0usize;
        let mut clip_idx = 0usize;
        let mut ids: Vec<String> = nodes.keys().cloned().collect();
        ids.sort();
        for id in ids {
            let Some(node) = nodes.get_mut(&id).and_then(Value::as_object_mut) else {
                continue;
            };
            let class_type = node
                .get("class_type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Some(inputs) = node.get_mut("inputs").and_then(Value::as_object_mut) else {
                continue;
            };
            match class_type.as_str() {
                "LoadImage" => {
                    let img_file = if load_idx == 0 {
                        unpainted_name
                    } else {
                        ref_fallback
                    };
                    inputs.insert("image".to_string(), json!(img_file));
                    load_idx += 1;
                }
                "CLIPTextEncode" => {
                    if clip_idx == 0 {
                        inputs.insert("text".to_string(), json!(prompt));
                    } else if clip_idx == 1 {
                        inputs.insert("text".to_string(), json!(negative_prompt));
                    }
                    clip_idx += 1;
                }
                "KSampler" | "KSamplerAdvanced" => {
                    inputs.insert("seed".to_string(), json!(seed));
                }
                "RandomNoise" => {
                    inputs.insert("noise_seed".to_string(), json!(seed));
                }
                _ => {}
            }
        }
    }

    Ok(root)
}

fn replace_placeholders_in_value(
    val: &mut Value,
    unpainted: &str,
    ref_img: &str,
    prompt: &str,
    negative: &str,
    seed: u64,
    hit: &mut bool,
) {
    match val {
        Value::String(s) => {
            if s == "{{SEED}}" {
                *val = json!(seed);
                *hit = true;
                return;
            }
            for (tok, rep) in [
                ("{{UNPAINTED_IMAGE}}", unpainted),
                ("{{REFERENCE_IMAGE}}", ref_img),
                ("{{PROMPT}}", prompt),
                ("{{NEGATIVE_PROMPT}}", negative),
            ] {
                if s.contains(tok) {
                    *s = s.replace(tok, rep);
                    *hit = true;
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                replace_placeholders_in_value(item, unpainted, ref_img, prompt, negative, seed, hit);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                replace_placeholders_in_value(v, unpainted, ref_img, prompt, negative, seed, hit);
            }
        }
        _ => {}
    }
}

/// Zone names that carry no meaning for the model (auto-extracted "Teinte 3", "Zone 2"…).
fn is_generic_zone_name(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    ["teinte", "tone", "zone", "couleur", "color"]
        .iter()
        .any(|p| low.starts_with(p))
}

/// Builds a short, instruction-style prompt (what FLUX.1-Kontext responds to best): colors are
/// spelled out in words, never as hex codes or paint brand names, which the model cannot read.
pub fn build_image_prompt(
    user_prompt: &str,
    ref_swatches: &[Rgb],
    has_reference: bool,
    scheme: &[SchemeZone],
) -> String {
    // Lighting and value contrast first: without it, Kontext keeps the flat studio lighting of
    // the unpainted render and produces a dull, low-contrast result.
    let mut out = String::from(
        "Paint this unpainted miniature as a competition-winning display piece with strong contrast: dramatic zenithal lighting, deep dark shadows in every recess, bright edge highlights, smooth glazed transitions and rich saturated colors.",
    );

    let mut named: Vec<String> = Vec::new();
    let mut unnamed: Vec<Rgb> = Vec::new();
    for zone in scheme.iter().take(8) {
        // Reference-image zones carry template names ("Armure / Corps", "Cape / Tissu"…) that do
        // not describe the subject: only their colors are meaningful.
        let from_reference = matches!(zone.source.as_str(), "Image de réf." | "Ref. image");
        if from_reference || is_generic_zone_name(&zone.name) {
            unnamed.push(zone.display_rgb());
        } else {
            named.push(format!(
                "{}: {}",
                zone_name_en(&zone.name).to_lowercase(),
                prompt_color(zone.display_rgb())
            ));
        }
    }
    if scheme.is_empty() {
        unnamed.extend_from_slice(ref_swatches);
    }
    if !named.is_empty() {
        out.push_str(&format!(" Color scheme — {}.", named.join("; ")));
    }
    if let Some(ramp) = value_ramp(&unnamed) {
        out.push_str(&format!(" Palette from shadows to highlights: {ramp}."));
    }
    if has_reference {
        out.push_str(" Match the palette, mood and material finish of the reference image.");
    }
    // The description is appended verbatim only if it was not already turned into zones (it is
    // often French, which the T5 text encoder handles poorly).
    let text_became_zones = scheme
        .iter()
        .any(|z| matches!(z.source.as_str(), "Texte" | "Prompt"));
    if !user_prompt.trim().is_empty() && !text_became_zones {
        out.push_str(&format!(" {}", user_prompt.trim().trim_end_matches('.')));
        out.push('.');
    }
    out.push_str(
        " Keep the sculpt, pose, proportions, details, base and composition exactly unchanged.",
    );
    out
}

/// Color wording for prompts: "muted" pushes the model towards flat, greyish renders.
fn prompt_color(color: Rgb) -> String {
    describe_color_en(color).replace("muted ", "")
}

/// Orders colors from dark to light and tags the extremes, so the model gets the value range
/// (`"dark brown (shadows), brown, beige (highlights)"`) instead of an unordered list.
fn value_ramp(colors: &[Rgb]) -> Option<String> {
    let mut sorted: Vec<Rgb> = colors.to_vec();
    sorted.sort_by(|a, b| a.to_lab().l.total_cmp(&b.to_lab().l));
    let mut words: Vec<String> = Vec::new();
    for c in &sorted {
        let w = prompt_color(*c);
        if !words.contains(&w) {
            words.push(w);
        }
    }
    match words.len() {
        0 => None,
        1 => words.pop(),
        n => {
            words[0].push_str(" (shadows)");
            words[n - 1].push_str(" (highlights)");
            Some(words.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tokio::sync::Mutex;

    struct MemRepo(Mutex<HashMap<String, String>>);

    #[async_trait::async_trait]
    impl SettingsRepository for MemRepo {
        async fn get(&self, key: &str) -> DomainResult<Option<String>> {
            Ok(self.0.lock().await.get(key).cloned())
        }
        async fn put(&self, key: &str, value: &str) -> DomainResult<()> {
            self.0.lock().await.insert(key.to_string(), value.to_string());
            Ok(())
        }
        async fn remove(&self, key: &str) -> DomainResult<()> {
            self.0.lock().await.remove(key);
            Ok(())
        }
    }

    #[test]
    fn bind_comfy_workflow_replaces_placeholders_and_auto_detects_nodes() {
        let bound = bind_comfy_workflow(
            FLUX_KONTEXT_WORKFLOW,
            "mini_1.png",
            Some("ref_2.png"),
            "Paint armor emerald green",
            "blurry",
            777,
        )
        .expect("flux template");
        assert_eq!(bound["4"]["inputs"]["image"], "mini_1.png");
        assert_eq!(bound["5"]["inputs"]["image"], "ref_2.png");
        assert_eq!(bound["8"]["inputs"]["text"], "Paint armor emerald green");
        assert_eq!(bound["13"]["inputs"]["seed"], 777);

        let raw_custom = r#"{
            "10": {"class_type": "LoadImage", "inputs": {"image": "old.png"}},
            "11": {"class_type": "CLIPTextEncode", "inputs": {"text": "old prompt"}},
            "12": {"class_type": "KSampler", "inputs": {"seed": 1}}
        }"#;
        let auto = bind_comfy_workflow(raw_custom, "a.png", None, "new prompt", "bad", 99)
            .expect("auto bind");
        assert_eq!(auto["10"]["inputs"]["image"], "a.png");
        assert_eq!(auto["11"]["inputs"]["text"], "new prompt");
        assert_eq!(auto["12"]["inputs"]["seed"], 99);
    }

    #[test]
    fn ollama_ps_lists_resident_models() {
        let body = json!({ "models": [
            { "name": "palettier-fig:latest", "size_vram": 9_000_000_000u64 },
            { "model": "gemma4:12b" }
        ]});
        assert_eq!(ollama_resident_models(&body), vec!["palettier-fig:latest", "gemma4:12b"]);
        assert!(ollama_resident_models(&json!({})).is_empty());
    }

    #[test]
    fn image_prompt_spells_scheme_colors_in_words() {
        let zone = |id: u8, name: &str, hex: &str| SchemeZone {
            id,
            name: name.to_string(),
            raw_hex: hex.to_string(),
            color_hex: hex.to_string(),
            source: String::new(),
            mix: None,
        };
        let prompt = build_image_prompt(
            "weathered look",
            &[],
            true,
            &[
                zone(1, "Visage / Peau", "#6B2E1F"),
                zone(2, "Teinte 2", "#EDE3C8"),
                SchemeZone { source: "Image de réf.".to_string(), ..zone(3, "Cape / Tissu", "#3A2A20") },
            ],
        );
        assert!(prompt.contains("face / skin: "), "{prompt}");
        assert!(prompt.contains("brown"), "{prompt}");
        assert!(prompt.contains("(shadows)"), "{prompt}");
        assert!(prompt.contains("(highlights)"), "{prompt}");
        assert!(!prompt.contains("muted"), "{prompt}");
        assert!(!prompt.to_lowercase().contains("cloak"), "{prompt}");
        assert!(prompt.contains("weathered look."), "{prompt}");
        assert!(!prompt.contains('#'), "{prompt}");
    }

    #[test]
    fn comfy_submit_error_object_and_node_errors_are_flattened() {
        let body = json!({
            "error": { "type": "prompt_outputs_failed_validation", "message": "Prompt outputs failed validation", "details": "" },
            "node_errors": { "1": {
                "class_type": "UnetLoaderGGUF",
                "errors": [{ "message": "Value not in list", "details": "unet_name: 'x.gguf' not in []" }]
            }}
        });
        let msg = describe_comfy_submit_error(&body);
        assert!(msg.contains("Prompt outputs failed validation"));
        assert!(msg.contains("UnetLoaderGGUF"));
        assert!(msg.contains("not in []"));
    }

    #[test]
    fn comfy_history_error_and_output_selection() {
        let failed = json!({
            "status": { "status_str": "error", "messages": [
                ["execution_start", {}],
                ["execution_error", { "node_type": "KSampler", "exception_message": "out of memory\n" }]
            ]},
            "outputs": {}
        });
        assert_eq!(comfy_execution_error(&failed).as_deref(), Some("KSampler : out of memory"));

        let ok = json!({
            "status": { "status_str": "success", "messages": [] },
            "outputs": {
                "4": { "images": [{ "filename": "canny.png", "type": "temp" }] },
                "9": { "images": [{ "filename": "final.png", "type": "output" }] }
            }
        });
        assert!(comfy_execution_error(&ok).is_none());
        assert_eq!(pick_comfy_output_image(&ok).and_then(|i| i["filename"].as_str()), Some("final.png"));
    }

    #[test]
    fn parse_gemini_image_response_decodes_tiny_png_and_note() {
        let map = palettier_domain::colorizer::demo_unpainted_miniature();
        let png = palettier_image::encode_png(&map).expect("encode");
        let b64 = BASE64.encode(png);
        let body = json!({
            "candidates": [{
                "content": {
                    "parts": [
                        { "text": "Applied imperial cobalt glaze." },
                        { "inlineData": { "mimeType": "image/png", "data": b64 } }
                    ]
                }
            }]
        });
        let (decoded, note) = parse_gemini_image_response(&body).expect("parse gemini img");
        assert_eq!(decoded.width, map.width);
        assert_eq!(note, "Applied imperial cobalt glaze.");
    }

    #[tokio::test]
    async fn image_gen_settings_roundtrip_and_validate_urls() {
        let repo = Arc::new(MemRepo(Mutex::new(HashMap::new())));
        let store = ImageGenSettingsStore::new(repo);
        let s = ImageGenSettings {
            backend: ImageGenBackend::GeminiImage,
            native_preset: NativeModelPreset::FluxKontextQ8,
            native_models_dir: "/tmp/models".to_string(),
            hf_token: "hf_test".to_string(),
            comfy_url: "http://127.0.0.1:8188".to_string(),
            comfy_profile: ComfyWorkflowProfile::SdxlControlNet,
            custom_workflow_json: String::new(),
            gemini_model: "gemini-2.5-flash-image".to_string(),
        };
        store.save(&s).await.expect("save");
        let loaded = store.load().await.expect("load");
        assert_eq!(loaded, s);
    }
}
