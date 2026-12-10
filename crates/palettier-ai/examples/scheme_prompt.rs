//! Prints the image prompt the app builds from reference images (built-in analysis path).
//! `cargo run -p palettier-ai --example scheme_prompt -- [scheme text] -- ref1.jpg [ref2.jpg…]`
#![allow(clippy::expect_used, clippy::unwrap_used)]
use palettier_ai::image_gen::build_image_prompt;
use palettier_domain::colorizer::propose_scheme;
use palettier_domain::i18n::Locale;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let split = args.iter().position(|a| a == "--").unwrap_or(0);
    let text = args[..split].join(" ");
    let refs: Vec<_> = args[split + 1..]
        .iter()
        .map(|p| palettier_image::decode_resized(&std::fs::read(p).unwrap(), 360).unwrap())
        .collect();
    let zones = propose_scheme(&refs, &text, &[], false, Locale::Fr);
    for z in &zones {
        eprintln!("zone {} {} {}", z.id, z.name, z.color_hex);
    }
    println!("{}", build_image_prompt(&text, &[], false, &zones));
}
