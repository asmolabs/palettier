//! Renders the mixing guide of a saved project to PDF (point it at a copy of the database).
//!
//! `cargo run -p palettier-pdf --example project_pdf -- <db dir> <project id> <out.pdf>`

use palettier_data::{
    Database, SeaOrmPaintCatalogRepository, SeaOrmPaletteRepository, SeaOrmProjectRepository,
};
use palettier_domain::i18n::Locale;
use palettier_domain::port::ProjectRepository;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, id, out] = args.as_slice() else {
        return Err("usage: project_pdf <db dir> <project id> <out.pdf>".into());
    };
    let db = Database::open(dir).await?;
    let catalog = Arc::new(SeaOrmPaintCatalogRepository::new(&db));
    let palettes = Arc::new(SeaOrmPaletteRepository::new(&db, catalog.clone()));
    let repo = SeaOrmProjectRepository::new(&db, catalog, palettes);
    let project = repo
        .find_with_photos(id.parse()?)
        .await?
        .ok_or("project not found")?;
    let guide = palettier_domain::guide::from_project(&project, Locale::Fr);
    let photo = project.photos.first().map(|p| p.data.as_slice());
    let pdf = palettier_pdf::guide_to_pdf(&guide, photo, Locale::Fr)?;
    std::fs::write(out, &pdf)?;
    println!("{} zones, {} bytes -> {out}", guide.zones.len(), pdf.len());
    Ok(())
}
