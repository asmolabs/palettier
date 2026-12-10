//! Prints the colors the app extracts from reference images, with their prompt wording.
#![allow(clippy::expect_used, clippy::unwrap_used)]
use palettier_domain::colorizer::{describe_color_en, extract_reference_colors};
fn main() {
    let maps: Vec<_> = std::env::args().skip(1)
        .map(|p| palettier_image::decode_resized(&std::fs::read(p).unwrap(), 360).unwrap())
        .collect();
    for m in &maps {
        for d in palettier_domain::image::ImagePalette::dominant(&palettier_domain::colorizer::subject_pixels(m), 7) {
            println!("  cluster {} share {:.2} {}", d.color.to_hex(), d.share, describe_color_en(d.color));
        }
    }
    for c in extract_reference_colors(&maps, 6) {
        println!("{} -> {}", c.to_hex(), describe_color_en(c));
    }
}
