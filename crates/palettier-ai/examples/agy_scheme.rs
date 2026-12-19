//! Live check of the `agy` engine on the color-scheme task.
//!
//! `cargo run -p palettier-ai --example agy_scheme -- <unpainted.jpg> [reference.jpg] [model]`

use palettier_ai::agy::AgyEngine;
use palettier_ai::engine::{ChatEngine, ImageAttachment};
use palettier_ai::{AiProvider, AiSettings, AiSpecialization, SCHEME_ADVICE_SCHEMA, SchemeAdvice};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut images = Vec::new();
    let mut model = AiProvider::Agy.default_model().to_string();
    for arg in &args {
        if std::path::Path::new(arg).is_file() {
            images.push(ImageAttachment::jpeg(std::fs::read(arg)?));
        } else {
            model = arg.clone();
        }
    }
    let settings = AiSettings::new(AiProvider::Agy, "agy", &model, "");
    let user = "Image 1 is the unpainted miniature, image 2 (if any) the color reference. \
                Propose the painting scheme as named zones with hex colors.";
    let started = std::time::Instant::now();
    let raw = AgyEngine::new(settings)
        .complete(
            AiSpecialization::MiniatureScheme.system_prompt(),
            user,
            &images,
            Some(&SCHEME_ADVICE_SCHEMA),
        )
        .await?;
    println!("[{model}] {:.1}s", started.elapsed().as_secs_f64());
    let advice: SchemeAdvice = serde_json::from_str(&raw)?;
    println!("{advice:#?}");
    Ok(())
}
