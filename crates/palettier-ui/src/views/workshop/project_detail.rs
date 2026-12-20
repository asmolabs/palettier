//! The open piece: its toolbar, tubes, warnings, zones, progress check and photo journal.

use palettier_i18n::ErrorText;
use super::projects::ProjectUi;
use super::zones::ZoneCard;
use crate::actions::projects;
use crate::state::{AppServices, AppState};
use crate::theme::{
    ColorSwatch, DeltaEBadge, MixingGuideCard, PaintSwatch, save_guide_pdf,
};
use base64::Engine;
use dioxus::prelude::*;
use palettier_domain::guide::MixingGuide;
use palettier_domain::i18n::Locale;
use palettier_domain::paint::{Paint, PaintSystem};
use palettier_domain::project::{
    MissingPaint, PhotoRole, Project, ProjectPhoto, fat_over_lean, missing_paints,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

fn sync_paints_stock(paints: &[Paint], catalog: &[Paint]) -> Vec<Paint> {
    let stock: HashMap<i64, bool> = catalog
        .iter()
        .filter_map(|p| p.id.map(|id| (id, p.in_stock)))
        .collect();
    paints
        .iter()
        .cloned()
        .map(|mut p| {
            if let Some(id) = p.id
                && let Some(&in_stock) = stock.get(&id)
            {
                p.in_stock = in_stock;
            }
            p
        })
        .collect()
}

fn project_guide_key(proj: &Project, locale: Locale) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    proj.id.hash(&mut h);
    proj.name.hash(&mut h);
    proj.subject.hash(&mut h);
    proj.approach.hash(&mut h);
    locale.code().hash(&mut h);
    let effective = proj.effective_paints();
    effective.len().hash(&mut h);
    for p in effective {
        p.id.hash(&mut h);
        p.hex_color.hash(&mut h);
        p.tint_hex.hash(&mut h);
    }
    proj.zones.len().hash(&mut h);
    for z in &proj.zones {
        z.name.hash(&mut h);
        z.material.hash(&mut h);
        z.layers.len().hash(&mut h);
        for l in &z.layers {
            l.role.hash(&mut h);
            l.target_hex.hash(&mut h);
            l.technique.as_db_str().hash(&mut h);
            l.kind.as_db_str().hash(&mut h);
        }
    }
    h.finish()
}

/// A photo as an inline `data:` URI.
fn data_uri(photo: &ProjectPhoto) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(&photo.data);
    format!("data:image/jpeg;base64,{b64}")
}

#[component]
pub fn ProjectDetail(proj: Project) -> Element {
    let state = use_context::<AppState>();
    let ui = use_context::<ProjectUi>();
    let locale = *state.locale.read();

    rsx! {
        div { class: "card",
            ProjectToolbar { proj: proj.clone() }

            if (ui.show_guide)() {
                ProjectGuide { proj: proj.clone() }
            }

            // Locked project paints banner + Sync button if palette changed
            if !proj.effective_paints().is_empty() {
                ProjectTubes { proj: proj.clone() }
            }

            // Fat-over-lean & missing tube substitutes
            ProjectWarnings { proj: proj.clone() }

            // Zones and layers with ValueLadderStrip + live Kubelka-Munk recipe + inline edit
            for (z_idx, _) in proj.zones.iter().enumerate() {
                ZoneCard { proj: proj.clone(), z_idx }
            }

            AddZoneRow { proj: proj.clone() }

            // Progress check observations
            if !ui.progress_observations.read().is_empty() {
                ProgressCard {}
            }

            // Photo journal with thumbnails
            if !proj.photos.is_empty() {
                div { class: "u-mt-16",
                    h3 { class: "card-title", {locale.tr("Journal photo", "Photo Journal")}, " ({proj.photos.len()})" }
                    div { class: "photo-grid",
                        for ph in proj.photos.clone() {
                            PhotoCard { proj: proj.clone(), ph }
                        }
                    }
                }
            }
        }
    }
}

/// Name and system of the piece, with the guide, export, photo and delete buttons.
#[component]
fn ProjectToolbar(proj: Project) -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let mut ui = use_context::<ProjectUi>();
    let locale = *state.locale.read();
    let show_guide = (ui.show_guide)();

    let export_guide = {
        let p_export = proj.clone();
        move |_| {
            let p_export = p_export.clone();
            spawn(async move {
                let loc = *state.locale.read();
                let photo_uri = projects::showcase_photo(&p_export).map(data_uri);
                let Ok(guide) = tokio::task::spawn_blocking(move || {
                    palettier_domain::guide::from_project(&p_export, loc)
                })
                .await
                else {
                    return;
                };
                match save_guide_pdf(&guide, photo_uri.as_deref(), loc).await {
                    Ok(Some(path)) => state.notify(format!(
                        "{} {}",
                        loc.tr("Guide enregistré :", "Guide saved:"),
                        path.display()
                    )),
                    Ok(None) => {}
                    Err(e) => state.notify(e),
                }
            });
        }
    };

    let add_photo = {
        let svc = services.clone();
        let p_for_check = proj.clone();
        move |_| {
            let svc = svc.clone();
            let p_for_check = p_for_check.clone();
            let role = *ui.photo_role_to_add.read();
            spawn(async move {
                let loc = *state.locale.read();
                let Some(id) = p_for_check.id else { return };
                let Some(file) = rfd::AsyncFileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                    .await
                else {
                    return;
                };
                let bytes = match crate::theme::read_image_file_bounded(file.path()) {
                    Ok(b) => b,
                    Err(err) => {
                        state.notify(err);
                        return;
                    }
                };
                if role == PhotoRole::Progress
                    && let Ok(obs) = projects::compare_to_plan(&svc, &p_for_check, &bytes)
                {
                    ui.progress_observations.set(obs);
                }
                if let Ok(updated) = projects::add_photo(&svc, id, bytes, role, file.file_name()).await {
                    ui.full_project.set(Some(updated));
                    state.notify(loc.tr("Photo ajoutée au journal de la pièce.", "Photo added to piece journal."));
                }
            });
        }
    };

    let export_card = {
        let p_card = proj.clone();
        move |_| {
            let loc = *state.locale.read();
            let photo_bytes = projects::showcase_photo(&p_card).map(|ph| ph.data.as_slice());
            let swatches: Vec<String> = p_card
                .effective_paints()
                .iter()
                .map(|p| p.hex_color.clone())
                .collect();
            match palettier_image::render_social_recipe_card(photo_bytes, &swatches) {
                Ok(card_png) => {
                    if let Some(dest) = rfd::FileDialog::new()
                        .add_filter("PNG Image", &["png"])
                        .set_file_name(format!("{}-recipe-card.png", p_card.name))
                        .save_file()
                    {
                        match std::fs::write(&dest, card_png) {
                            Ok(()) => state.notify(loc.tr(
                                "Carte recette PNG exportée avec succès !",
                                "Recipe card PNG exported successfully!",
                            )),
                            Err(err) => state.notify(format!(
                                "{}: {err}",
                                loc.tr("Échec d'export de la carte", "Card export failed")
                            )),
                        }
                    }
                }
                Err(err) => state.notify(err.message(loc)),
            }
        }
    };

    let mut confirm_delete = use_signal(|| false);
    let delete = {
        let pid = proj.id;
        let pname = proj.name.clone();
        move |_| {
            if !confirm_delete() {
                confirm_delete.set(true);
                return;
            }
            confirm_delete.set(false);
            let svc = services.clone();
            let pname = pname.clone();
            spawn(async move {
                if let Some(id) = pid
                    && let Ok(all) = projects::delete_project(&svc, id).await
                {
                    ui.selected_id.set(all.first().and_then(|p| p.id));
                    state.projects.set(all);
                    let msg = match *state.locale.peek() {
                        Locale::Fr => format!("Projet « {pname} » supprimé."),
                        Locale::En => format!("Project “{pname}” deleted."),
                    };
                    state.notify(msg);
                }
            });
        }
    };

    rsx! {
        div { class: "row-between u-mb-12",
            div {
                h2 { class: "card-title u-fs-19 u-mb-2",
                    "{proj.name} "
                    span {
                        class: if proj.system == PaintSystem::Acrylic { "pill pill-acrylic" } else { "pill pill-oil" },
                        title: "{proj.system.summary_i18n(locale)}",
                        "{proj.system.label(locale)}"
                    }
                }
                span { class: "muted",
                    if !proj.subject.trim().is_empty() {
                        "{locale.tr(\"Sujet\", \"Subject\")} : {proj.subject} · "
                    }
                    "{proj.effective_paints().len()} ",
                    {locale.tr("tubes", "tubes")}
                }
            }
            div { class: "row project-toolbar",
                button {
                    class: if show_guide { "btn-primary" } else { "btn" },
                    onclick: move |_| ui.show_guide.set(!show_guide),
                    if show_guide {
                        {locale.tr("← Retour aux couches", "← Back to layers")}
                    } else {
                        {locale.tr("Guide de mélanges", "Mixing guide")}
                    }
                }
                button {
                    class: "btn",
                    onclick: export_guide,
                    title: locale.tr("Enregistrer le guide de mélanges en PDF A4", "Save the mixing guide as an A4 PDF"),
                    {locale.tr("⬇ Guide PDF", "⬇ Guide PDF")}
                }
                span { class: "toolbar-sep" }
                select {
                    value: "{(ui.photo_role_to_add)().as_db_str()}",
                    onchange: move |e| {
                        if let Ok(r) = PhotoRole::from_str(&e.value()) {
                            ui.photo_role_to_add.set(r);
                        }
                    },
                    for r in PhotoRole::ALL {
                        option { value: "{r.as_db_str()}", "{locale.tr(\"Photo\", \"Photo\")} : {r.label(locale)}" }
                    }
                }
                button {
                    class: "btn",
                    onclick: add_photo,
                    {locale.tr("+ Photo", "+ Photo")}
                }
                button {
                    class: "btn",
                    onclick: export_card,
                    title: locale.tr("Une image carrée avec la photo et les couleurs, à partager", "A square image with the photo and the colours, to share"),
                    {locale.tr("Carte à partager", "Share card")}
                }
                span { class: "toolbar-spacer" }
                if confirm_delete() {
                    button {
                        class: "btn",
                        onclick: move |_| confirm_delete.set(false),
                        {locale.tr("Annuler", "Cancel")}
                    }
                }
                button {
                    class: "btn-danger",
                    onclick: delete,
                    if confirm_delete() {
                        {locale.tr("Supprimer définitivement", "Delete for good")}
                    } else {
                        {locale.tr("Supprimer", "Delete")}
                    }
                }
            }
        }
    }
}

/// The printable mixing guide of the piece, shown in place of the layers.
#[component]
fn ProjectGuide(proj: Project) -> Element {
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();
    let photo_uri = projects::showcase_photo(&proj).map(data_uri);

    let key = project_guide_key(&proj, locale);
    let mut computed_key = use_signal(|| 0u64);
    let mut guide_state = use_signal(|| None::<MixingGuide>);

    if *computed_key.read() != key {
        computed_key.set(key);
        guide_state.set(None);
        let p_compute = proj.clone();
        spawn(async move {
            let Ok(guide) = tokio::task::spawn_blocking(move || {
                palettier_domain::guide::from_project(&p_compute, locale)
            })
            .await
            else {
                return;
            };
            if *computed_key.peek() == key {
                guide_state.set(Some(guide));
            }
        });
    }

    rsx! {
        div { class: "u-mb-18",
            match guide_state.read().as_ref() {
                None => rsx! {
                    div { class: "card-subtle muted u-fs-12",
                        {locale.tr("Calcul du guide de mélanges…", "Computing mixing guide…")}
                    }
                },
                Some(guide) => rsx! {
                    MixingGuideCard {
                        guide: guide.clone(),
                        photo_data_uri: photo_uri,
                        on_notify: move |msg: String| state.notify(msg),
                    }
                },
            }
        }
    }
}

/// The tubes locked in the piece, with a button to take the palette's current tubes.
#[component]
fn ProjectTubes(proj: Project) -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let mut ui = use_context::<ProjectUi>();
    let locale = *state.locale.read();

    let sync = {
        let p_sync = proj.clone();
        move |_| {
            let svc = services.clone();
            let p_sync = p_sync.clone();
            spawn(async move {
                let loc = *state.locale.read();
                if let Ok(change) = projects::sync_project_paints(&svc, &p_sync).await {
                    ui.show_reloaded(state, &svc, change).await;
                    state.notify(loc.tr("Palette du projet synchronisée avec la composition actuelle.", "Project palette synced with current composition."));
                }
            });
        }
    };

    let live_tubes = sync_paints_stock(proj.effective_paints(), &state.paints.read());

    rsx! {
        div { class: "card-subtle u-mb-14",
            div { class: "row-between u-mb-8",
                span { class: "field-label u-m-0",
                    {locale.tr("Tubes du projet", "Project Tubes")}, " ({live_tubes.len()})"
                }
                if proj.diverges_from_palette() {
                    button {
                        class: "btn-primary",
                        onclick: sync,
                        {locale.tr("Reprendre la palette actuelle", "Sync with current palette")}
                    }
                }
            }
            div { class: "row",
                for pt in live_tubes {
                    div { class: "pill u-gap-6 u-p-3-9",
                        PaintSwatch {
                            masstone_hex: pt.hex_color.clone(),
                            tint_hex: pt.tint_hex.clone(),
                            width: 22,
                            height: 14,
                        }
                        span { "{pt.name}" }
                        if !pt.in_stock {
                            span { class: "u-c-danger u-fs-10",
                                " (", {locale.tr("hors stock", "out of stock")}, ")"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Fat-over-lean (and acrylic-over-oil) warnings, and out-of-stock tubes with their substitutes.
#[component]
fn ProjectWarnings(proj: Project) -> Element {
    let state = use_context::<AppState>();
    let locale = *state.locale.read();

    let risks = fat_over_lean::inspect_project(&proj, locale);
    let catalog_snapshot = state.paints.read();
    let live_effective = sync_paints_stock(proj.effective_paints(), &catalog_snapshot);
    let owned_paints: Vec<_> = catalog_snapshot
        .iter()
        .filter(|p| p.in_stock)
        .cloned()
        .collect();
    let missing = missing_paints(&live_effective, &owned_paints);

    rsx! {
        if !risks.is_empty() {
            div { class: "card-subtle u-bc-pill-warn-border u-mb-14",
                strong { class: "u-c-pill-warn-text",
                    {locale.tr("Avertissements Gras sur Maigre", "Fat Over Lean Warnings")}, " ({risks.len()})"
                }
                for r in risks {
                    div { class: "muted u-fs-12 u-mt-4", "• {r.where_name} ({r.under} → {r.over}) : {r.explanation}" }
                }
            }
        }
        if !missing.is_empty() {
            div { class: "card-subtle u-bc-accent u-mb-14",
                strong {
                    {locale.tr("Tubes hors stock et substituts sur votre étagère", "Out-of-stock tubes & substitutes in your drawer")}, " ({missing.len()})"
                }
                for m in missing {
                    ProjectSubstituteRow { proj: proj.clone(), m }
                }
            }
        }
    }
}

#[component]
fn ProjectSubstituteRow(proj: Project, m: MissingPaint) -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let mut ui = use_context::<ProjectUi>();
    let locale = *state.locale.read();
    let absent_id = m.paint.id;

    let replace = move |replacement: palettier_domain::paint::Paint| {
        let svc = services.clone();
        let proj = proj.clone();
        spawn(async move {
            let loc = *state.locale.read();
            if let Ok(change) = projects::substitute_project_paint(&svc, &proj, absent_id, replacement).await {
                ui.show_reloaded(state, &svc, change).await;
                state.notify(loc.tr("Tube hors stock remplacé par son équivalent en stock.", "Out-of-stock tube replaced with in-stock substitute."));
            }
        });
    };

    rsx! {
        div { class: "row-between u-mt-8 u-pt-6 u-bt-1-solid-border-subtle",
            div { class: "row",
                ColorSwatch { hex: m.paint.hex_color.clone(), size: 20 }
                strong { "{m.paint.display_name()}" }
                if let Some(ref near) = m.nearest {
                    span { class: "muted", "→" }
                    ColorSwatch { hex: near.hex_color.clone(), size: 20 }
                    DeltaEBadge { delta_e: m.delta_e }
                }
                span { class: "muted u-fs-12", "{m.verdict(locale)}" }
            }
            if let Some(replacement) = m.nearest.clone() {
                button {
                    class: "btn-primary",
                    class: "u-p-3-10 u-fs-11p5",
                    onclick: move |_| replace(replacement.clone()),
                    {locale.tr("Remplacer dans le projet", "Replace in project")}
                }
            }
        }
    }
}

/// Name and material of a new zone.
#[component]
fn AddZoneRow(proj: Project) -> Element {
    let state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let mut ui = use_context::<ProjectUi>();
    let locale = *state.locale.read();

    let add = move |_| {
        let loc = *state.locale.read();
        let zname = (ui.new_zone_name)();
        if zname.trim().is_empty() {
            return;
        }
        let zmat = (ui.new_zone_mat)();
        let svc = services.clone();
        let proj = proj.clone();
        spawn(async move {
            if let Ok(Some(change)) = projects::add_zone(&svc, &proj, &zname, &zmat, loc).await {
                ui.show(state, change);
                ui.new_zone_name.set(String::new());
                ui.new_zone_mat.set(String::new());
            }
        });
    };

    rsx! {
        div { class: "row u-mt-10",
            input {
                r#type: "text",
                placeholder: locale.tr("Nouvelle zone (ex. Manteau)", "New zone (e.g. Coat)"),
                value: "{ui.new_zone_name}",
                oninput: move |ev| ui.new_zone_name.set(ev.value())
            }
            input {
                r#type: "text",
                placeholder: locale.tr("Matière (ex. Drap de laine)", "Material (e.g. Wool cloth)"),
                value: "{ui.new_zone_mat}",
                oninput: move |ev| ui.new_zone_mat.set(ev.value())
            }
            button {
                class: "btn",
                onclick: add,
                {locale.tr("+ Ajouter la zone", "+ Add zone")}
            }
        }
    }
}

/// The colours measured on a progress photo, against the planned coats.
#[component]
fn ProgressCard() -> Element {
    let state = use_context::<AppState>();
    let mut ui = use_context::<ProjectUi>();
    let locale = *state.locale.read();

    rsx! {
        div { class: "card-subtle u-mt-16 u-bc-accent",
            div { class: "row-between u-mb-8",
                strong { {locale.tr("Comparaison d'avancement sur la photo relevée", "Progress comparison on sampled photo")} }
                button {
                    class: "btn",
                    onclick: move |_| ui.progress_observations.set(Vec::new()),
                    {locale.tr("Fermer", "Close")}
                }
            }
            for obs in ui.progress_observations.read().iter() {
                div { class: "row-between u-p-5-0 u-bt-1-solid-border-subtle",
                    div { class: "row",
                        ColorSwatch { hex: obs.measured.to_hex(), size: 22 }
                        if let Some(target) = obs.target {
                            span { class: "muted", "vs" }
                            ColorSwatch { hex: target.to_hex(), size: 22 }
                        }
                        span { class: "u-fs-12p5", "{obs.verdict(locale)}" }
                    }
                    if obs.matches_plan() {
                        DeltaEBadge { delta_e: obs.delta_e }
                    }
                }
            }
        }
    }
}

/// One photo of the journal, with « compare to plan » and remove.
#[component]
fn PhotoCard(proj: Project, ph: ProjectPhoto) -> Element {
    let state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let mut ui = use_context::<ProjectUi>();
    let locale = *state.locale.read();
    let src = data_uri(&ph);

    let compare = {
        let svc = services.clone();
        let ph_data = ph.data.clone();
        let proj = proj.clone();
        move |_| {
            if let Ok(obs) = projects::compare_to_plan(&svc, &proj, &ph_data) {
                ui.progress_observations.set(obs);
            }
        }
    };

    let remove = move |(pid, fid): (i64, i64)| {
        let svc = services.clone();
        spawn(async move {
            if let Ok(updated) = projects::remove_photo(&svc, pid, fid).await {
                ui.full_project.set(Some(updated));
            }
        });
    };

    rsx! {
        div { class: "card-subtle",
            img {
                class: "photo-thumb",
                src: "{src}",
                alt: "{ph.caption}",
            }
            div { class: "row-between",
                strong { class: "u-fs-12 u-o-hidden u-tov-ellipsis", "{ph.caption}" }
                span { class: "pill", "{ph.role.label(locale)}" }
            }
            div { class: "row u-mt-6",
                button {
                    class: "btn",
                    class: "u-p-3-8 u-fs-11",
                    onclick: compare,
                    {locale.tr("Comparer au plan", "Compare to plan")}
                }
                if let (Some(pid), Some(fid)) = (proj.id, ph.id) {
                    button {
                        class: "btn-danger",
                        class: "u-p-3-8 u-fs-11",
                        onclick: move |_| remove((pid, fid)),
                        "✕"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sync_paints_stock;
    use palettier_domain::paint::Paint;

    #[test]
    fn sync_paints_stock_updates_snapshot_from_catalog() {
        let mut stale = Paint::new("Vallejo", "Black", "#101010");
        stale.id = Some(42);
        stale.in_stock = false;

        let mut catalog_paint = stale.clone();
        catalog_paint.in_stock = true;

        let synced = sync_paints_stock(&[stale], &[catalog_paint]);
        assert_eq!(synced.len(), 1);
        assert!(synced[0].in_stock);
    }
}
