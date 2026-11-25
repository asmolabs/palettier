#![forbid(unsafe_code)]

//! Pure-Rust local miniature image diffusion engine built on HuggingFace `candle` + `hf-hub`.
//!
//! Executes `FLUX.1-Kontext` sequentially in 4 memory-bounded stages (`CLIP + quantized T5-XXL` ->
//! `VAE encode` -> `GGUF Flux DiT rectified-flow denoising` -> `VAE decode`) so quantized weights
//! run cleanly on 24 GB and 32 GB Apple Silicon Macs without Python or Docker.

pub mod pipeline;
pub mod weights;

pub use pipeline::{
    NativeGenerationRequest, device_summary, nchw_to_pixel_map, pack_latents_with_id,
    pixel_map_to_nchw, run_flux_kontext, run_flux_kontext_with_progress, select_device,
};
pub use weights::{
    NativeModelPreset, PresetWeightStatus, ResolvedWeights, WeightDownloadProgress,
    WeightFileStatus, WeightRole, WeightSpec, default_models_dir, download_preset_weights,
    download_preset_weights_with_progress, effective_models_dir, inspect_preset_weights,
    resolve_weights,
};
