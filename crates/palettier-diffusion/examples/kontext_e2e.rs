//! Manual end-to-end check of the native FLUX.1-Kontext pipeline (needs downloaded weights).
//! Optional `PROMPT` env var overrides the default prompt.
//! `cargo run --release -p palettier-diffusion --features metal --example kontext_e2e -- <out.png> [input.png]`
#![allow(clippy::expect_used, clippy::unwrap_used)]
use palettier_diffusion::{NativeGenerationRequest, NativeModelPreset, default_models_dir, resolve_weights, run_flux_kontext_with_progress};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "kontext_out.png".into());
    let unpainted = match args.get(2) {
        Some(p) => palettier_image::decode_resized(&std::fs::read(p).expect("read input"), 720).expect("decode"),
        None => palettier_domain::colorizer::demo_unpainted_miniature(),
    };
    let weights = resolve_weights(&default_models_dir(), NativeModelPreset::FluxKontextQ4).expect("weights");
    let req = NativeGenerationRequest {
        unpainted,
        reference: None,
        prompt: std::env::var("PROMPT").unwrap_or_else(|_| "Paint this miniature with a deep blue armor, gold trim and a brown leather belt, realistic miniature paint finish. Keep the sculpt, pose and base unchanged.".into()),
        steps: 18,
        guidance: 2.5,
        seed: 42,
    };
    let start = std::time::Instant::now();
    let cb = |pct: u8, msg: String| eprintln!("[{:>6.1}s] {pct:>3}% {msg}", start.elapsed().as_secs_f32());
    let map = run_flux_kontext_with_progress(&weights, &req, Some(&cb)).expect("generation");
    std::fs::write(&out, palettier_image::encode_png(&map).expect("png")).expect("write");
    eprintln!("OK {}x{} -> {out} in {:.1}s", map.width, map.height, start.elapsed().as_secs_f32());
}
