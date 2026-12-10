//! Interactive local miniature colorization studio:
//! Load an unpainted / undercoated miniature photo, supply reference images or a text scheme,
//! constrain colors to the active palette with Kubelka-Munk mixes, refine zones by click/brush,
//! compare before/after, and export directly to Mixer, Eyedropper, or a new Project.

use super::shared::open_in_mixer;
use crate::state::{AppServices, AppState, Section};
use crate::theme::{ColorSwatch, DeltaEBadge};
use base64::Engine as _;
use chrono::Utc;
use dioxus::prelude::*;
use palettier_ai::{ImageGenBackend, ImageGenRequest, SampledZone};
use palettier_domain::color::Rgb;
use palettier_domain::colorizer::{
    BrushMode, ColorizerCanvas, SchemePreset, SchemeZone, demo_unpainted_miniature,
    propose_scheme,
};
use palettier_domain::i18n::Locale;
use palettier_domain::image::PixelMap;
use palettier_domain::paint::Paint;
use palettier_domain::palette::Palette;
use palettier_domain::plan::{ColourGroup, plan_from_sampled, unique_name};
use palettier_domain::project::{PhotoRole, ProjectPhoto};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum CompareMode {
    #[default]
    SideBySide,
    SplitSlider,
    PreviewOnly,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct ColorSchemeState {
    mini_label: Signal<String>,
    canvas: Signal<Option<ColorizerCanvas>>,
    orig_uri: Signal<Option<String>>,
    preview_uri: Signal<Option<String>>,
    ref_photos: Signal<Vec<(String, String, PixelMap)>>,
    prompt_text: Signal<String>,
    constrain_palette: Signal<bool>,
    zones: Signal<Vec<SchemeZone>>,
    active_zone_id: Signal<u8>,
    brush_mode: Signal<BrushMode>,
    brush_radius: Signal<usize>,
    strength: Signal<f64>,
    compare_mode: Signal<CompareMode>,
    split_pct: Signal<u32>,
    project_name: Signal<String>,
    ai_running: Signal<bool>,
    ai_notes: Signal<Option<(String, String)>>,
    img_gen_running: Signal<bool>,
    rendered_preview: Signal<Option<PixelMap>>,
}

impl ColorSchemeState {
    pub(super) fn new() -> Self {
        Self {
            mini_label: Signal::new(String::new()),
            canvas: Signal::new(None),
            orig_uri: Signal::new(None),
            preview_uri: Signal::new(None),
            ref_photos: Signal::new(Vec::new()),
            prompt_text: Signal::new(String::new()),
            constrain_palette: Signal::new(false),
            zones: Signal::new(Vec::new()),
            active_zone_id: Signal::new(1),
            brush_mode: Signal::new(BrushMode::Fill),
            brush_radius: Signal::new(12),
            strength: Signal::new(0.88),
            compare_mode: Signal::new(CompareMode::SideBySide),
            split_pct: Signal::new(50),
            project_name: Signal::new(String::new()),
            ai_running: Signal::new(false),
            ai_notes: Signal::new(None),
            img_gen_running: Signal::new(false),
            rendered_preview: Signal::new(None),
        }
    }
}

fn encode_map_uri(map: &PixelMap) -> Option<String> {
    let png = palettier_image::encode_png(map).ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(png);
    Some(format!("data:image/png;base64,{b64}"))
}

fn rerender_preview(mut s: ColorSchemeState) {
    s.rendered_preview.set(None);
    let Some(ref canvas) = *s.canvas.read() else {
        s.preview_uri.set(None);
        return;
    };
    let zones = s.zones.read().clone();
    let strength = *s.strength.read();
    let rendered = canvas.render(&zones, strength);
    s.preview_uri.set(encode_map_uri(&rendered));
}

fn load_miniature_map(
    mut s: ColorSchemeState,
    label: String,
    map: PixelMap,
    candidates: &[Paint],
    locale: Locale,
) {
    let orig_uri = encode_map_uri(&map);
    let mut canvas = ColorizerCanvas::from_pixel_map(&map);
    let mut zones = s.zones.read().clone();
    if zones.is_empty() {
        let refs: Vec<PixelMap> = s
            .ref_photos
            .read()
            .iter()
            .map(|(_, _, pm)| pm.clone())
            .collect();
        zones = propose_scheme(
            &refs,
            &s.prompt_text.read(),
            candidates,
            *s.constrain_palette.read(),
            locale,
        );
        if let Some(first) = zones.first() {
            s.active_zone_id.set(first.id);
        }
        s.zones.set(zones.clone());
    }
    canvas.auto_segment(&zones);
    let rendered = canvas.render(&zones, *s.strength.read());
    s.mini_label.set(label);
    s.orig_uri.set(orig_uri);
    s.canvas.set(Some(canvas));
    s.preview_uri.set(encode_map_uri(&rendered));
}

fn resolve_all_zones(mut s: ColorSchemeState, candidates: &[Paint]) {
    let constrain = *s.constrain_palette.read();
    let mut updated = s.zones.read().clone();
    for z in &mut updated {
        z.resolve_with_palette(candidates, constrain);
    }
    s.zones.set(updated);
    rerender_preview(s);
}

fn ref_maps(s: ColorSchemeState) -> Vec<PixelMap> {
    s.ref_photos.read().iter().map(|(_, _, pm)| pm.clone()).collect()
}

/// Inputs of one painted-preview render.
struct RenderJob {
    svc: AppServices,
    unpainted: PixelMap,
    refs: Vec<PixelMap>,
    prompt: String,
    /// Zones whose colors drive the prompt (empty: colors are extracted from the render).
    scheme: Vec<SchemeZone>,
    candidates: Vec<Paint>,
    constrain: bool,
    /// Replace the notes card with the renderer's notes (keeps the analysis notes otherwise).
    overwrite_notes: bool,
}

/// Runs the configured image generator with live progress, then shows the painted preview.
/// Always clears `img_gen_running` when done.
async fn render_painted_preview(mut state: AppState, mut s: ColorSchemeState, job: RenderJob) {
    let loc = *state.locale.read();
    let init_msg = loc
        .tr(
            "Préparation du pipeline de rendu IA…",
            "Preparing AI rendering pipeline…",
        )
        .to_string();
    state.start_busy(
        loc.tr("Génération de l'aperçu peint", "Generating Painted Preview"),
        init_msg.clone(),
        None,
    );
    let (tx, mut rx) = tokio::sync::watch::channel((None::<u8>, init_msg));
    let ref_slices: Vec<&PixelMap> = job.refs.iter().collect();
    let fut = job.svc.image_gen_service.generate_with_progress(
        ImageGenRequest {
            unpainted: &job.unpainted,
            references: &ref_slices,
            prompt_text: &job.prompt,
            scheme: &job.scheme,
            palette: &job.candidates,
            constrain_palette: job.constrain,
            locale: loc,
        },
        Some(tx),
    );
    tokio::pin!(fut);
    let res = loop {
        tokio::select! {
            r = &mut fut => break r,
            changed = rx.changed() => {
                if changed.is_ok() {
                    let (pct, msg) = rx.borrow().clone();
                    state.update_busy(msg, pct);
                }
            }
        }
    };
    s.img_gen_running.set(false);
    state.stop_busy();
    match res {
        Ok(generated) => {
            if job.scheme.is_empty() {
                if let Some(first) = generated.zones.first() {
                    s.active_zone_id.set(first.id);
                }
                s.zones.set(generated.zones.clone());
            }
            if job.overwrite_notes || s.ai_notes.read().is_none() {
                s.ai_notes.set(Some((
                    loc.tr("Rendu photoréaliste", "Photorealistic Render").to_string(),
                    generated.notes.clone(),
                )));
            }
            s.preview_uri.set(encode_map_uri(&generated.pixel_map));
            s.rendered_preview.set(Some(generated.pixel_map));
            state.notify(loc.tr(
                "Aperçu peint généré avec les couleurs du schéma.",
                "Painted preview generated with the scheme colors.",
            ));
        }
        Err(e) => state.notify_error(e.message(loc)),
    }
}

#[component]
pub(super) fn ColorSchemeStudio(candidates: Vec<Paint>, palette_name: String) -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let mut s = use_context::<ColorSchemeState>();
    let locale = *state.locale.read();
    let system = *state.paint_system.read();

    let cands_for_load = candidates.clone();
    let pick_unpainted = move |_| {
        let cands = cands_for_load.clone();
        spawn(async move {
            let loc = *state.locale.read();
            if let Some(file) = rfd::AsyncFileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
                .await
            {
                match crate::theme::read_image_file_bounded(file.path()) {
                    Ok(bytes) => match palettier_image::decode_resized(&bytes, 520) {
                        Ok(map) => {
                            load_miniature_map(s, file.file_name(), map, &cands, loc);
                        }
                        Err(e) => state.notify_error(e.message(loc)),
                    },
                    Err(err) => state.notify_error(err),
                }
            }
        });
    };

    let cands_for_demo = candidates.clone();
    let load_demo = move |_| {
        let demo = demo_unpainted_miniature();
        let label = locale
            .tr("Figurine zénithale (démo)", "Zenithal miniature (demo)")
            .to_string();
        load_miniature_map(s, label, demo, &cands_for_demo, locale);
    };

    let add_ref_image = move |_| {
        spawn(async move {
            let loc = *state.locale.read();
            if let Some(files) = rfd::AsyncFileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                .pick_files()
                .await
            {
                for file in files {
                    match crate::theme::read_image_file_bounded(file.path()) {
                        Ok(bytes) => match palettier_image::decode_resized(&bytes, 360) {
                            Ok(pm) => {
                                if let Some(thumb) = encode_map_uri(&pm) {
                                    s.ref_photos.write().push((file.file_name(), thumb, pm));
                                }
                            }
                            Err(e) => state.notify_error(e.message(loc)),
                        },
                        Err(err) => state.notify_error(err),
                    }
                }
            }
        });
    };

    let cands_for_propose = candidates.clone();
    let run_propose = move |_| {
        let refs: Vec<PixelMap> = s
            .ref_photos
            .read()
            .iter()
            .map(|(_, _, pm)| pm.clone())
            .collect();
        let zones = propose_scheme(
            &refs,
            &s.prompt_text.read(),
            &cands_for_propose,
            *s.constrain_palette.read(),
            locale,
        );
        if let Some(first) = zones.first() {
            s.active_zone_id.set(first.id);
        }
        s.ai_notes.set(None);
        s.zones.set(zones.clone());
        if let Some(ref mut canvas) = *s.canvas.write() {
            canvas.auto_segment(&zones);
        }
        rerender_preview(s);
    };

    let cands_for_ai = candidates.clone();
    let svc_for_ai = services.clone();
    let run_ai_propose = move |_| {
        if *s.ai_running.read() {
            return;
        }
        s.ai_running.set(true);
        let svc = svc_for_ai.clone();
        let cands = cands_for_ai.clone();
        let unpainted = s.canvas.read().as_ref().map(|c| c.original_pixel_map());
        let refs: Vec<PixelMap> = s
            .ref_photos
            .read()
            .iter()
            .map(|(_, _, pm)| pm.clone())
            .collect();
        let prompt = s.prompt_text.read().clone();
        let constrain = *s.constrain_palette.read();

        spawn(async move {
            let loc = *state.locale.read();
            state.start_busy(
                loc.tr("Analyse IA du schéma de couleurs", "AI Color Scheme Analysis"),
                loc.tr(
                    "Interrogation du modèle palettier-fig…",
                    "Querying specialized palettier-fig model…",
                ),
                None,
            );
            let ref_slices: Vec<&PixelMap> = refs.iter().collect();
            let res = svc
                .scheme_advisor
                .advise(unpainted.as_ref(), &ref_slices, &prompt, &cands, constrain, loc)
                .await;
            s.ai_running.set(false);
            state.stop_busy();
            match res {
                Ok(proposed) => {
                    if let Some(first) = proposed.zones.first() {
                        s.active_zone_id.set(first.id);
                    }
                    s.zones.set(proposed.zones.clone());
                    s.ai_notes.set(Some((proposed.title.clone(), proposed.general_notes.clone())));
                    if let Some(ref mut canvas) = *s.canvas.write() {
                        if proposed.anchors.is_empty() {
                            canvas.auto_segment(&proposed.zones);
                        } else {
                            canvas.apply_anchor_assignments(&proposed.anchors);
                        }
                    }
                    rerender_preview(s);
                    state.notify(loc.tr(
                        "Schéma placé via l'IA locale spécialisée (palettier-fig).",
                        "Scheme placed via specialized local AI (palettier-fig).",
                    ));
                }
                Err(e) => state.notify_error(e.message(loc)),
            }
        });
    };

    let cands_for_img = candidates.clone();
    let svc_for_img = services.clone();
    let run_realistic_render = move |_| {
        if *s.img_gen_running.read() {
            return;
        }
        let Some(unpainted) = s.canvas.read().as_ref().map(|c| c.original_pixel_map()) else {
            state.notify_error(locale.tr(
                "Chargez d'abord une photo de figurine non peinte.",
                "Load an unpainted miniature photo first.",
            ));
            return;
        };
        s.img_gen_running.set(true);
        let job = RenderJob {
            svc: svc_for_img.clone(),
            unpainted,
            refs: ref_maps(s),
            prompt: s.prompt_text.read().clone(),
            scheme: s.zones.read().clone(),
            candidates: cands_for_img.clone(),
            constrain: *s.constrain_palette.read(),
            overwrite_notes: true,
        };
        spawn(render_painted_preview(state, s, job));
    };

    // One-click flow: analyse references + prompt into named color zones (local AI, falling back
    // to the built-in analysis), apply them, then render a painted preview with those colors.
    let cands_for_full = candidates.clone();
    let svc_for_full = services.clone();
    let run_full_proposal = move |_| {
        if *s.img_gen_running.read() || *s.ai_running.read() {
            return;
        }
        let Some(unpainted) = s.canvas.read().as_ref().map(|c| c.original_pixel_map()) else {
            state.notify_error(locale.tr(
                "Chargez d'abord une photo de figurine non peinte.",
                "Load an unpainted miniature photo first.",
            ));
            return;
        };
        let refs = ref_maps(s);
        let prompt = s.prompt_text.read().clone();
        if refs.is_empty() && prompt.trim().is_empty() {
            state.notify_error(locale.tr(
                "Ajoutez au moins une image de référence ou une description du schéma.",
                "Add at least one reference image or a scheme description.",
            ));
            return;
        }
        s.img_gen_running.set(true);
        let svc = svc_for_full.clone();
        let cands = cands_for_full.clone();
        let constrain = *s.constrain_palette.read();

        spawn(async move {
            let loc = *state.locale.read();
            state.start_busy(
                loc.tr("Proposition complète", "Full proposal"),
                loc.tr(
                    "1/2 · Analyse des références et extraction des couleurs…",
                    "1/2 · Analysing references and extracting colors…",
                ),
                None,
            );
            let ref_slices: Vec<&PixelMap> = refs.iter().collect();
            let advised = svc
                .scheme_advisor
                .advise(Some(&unpainted), &ref_slices, &prompt, &cands, constrain, loc)
                .await;
            let zones = match advised {
                Ok(proposed) => {
                    s.ai_notes
                        .set(Some((proposed.title.clone(), proposed.general_notes.clone())));
                    if let Some(ref mut canvas) = *s.canvas.write() {
                        if proposed.anchors.is_empty() {
                            canvas.auto_segment(&proposed.zones);
                        } else {
                            canvas.apply_anchor_assignments(&proposed.anchors);
                        }
                    }
                    proposed.zones
                }
                Err(e) => {
                    state.notify(format!(
                        "{} ({})",
                        loc.tr(
                            "IA locale indisponible, analyse intégrée utilisée",
                            "Local AI unavailable, built-in analysis used",
                        ),
                        e.message(loc)
                    ));
                    let zones = propose_scheme(&refs, &prompt, &cands, constrain, loc);
                    s.ai_notes.set(None);
                    if let Some(ref mut canvas) = *s.canvas.write() {
                        canvas.auto_segment(&zones);
                    }
                    zones
                }
            };
            state.stop_busy();
            if zones.is_empty() {
                s.img_gen_running.set(false);
                state.notify_error(loc.tr(
                    "Aucune couleur exploitable trouvée dans les références ou la description.",
                    "No usable color found in the references or description.",
                ));
                return;
            }
            if let Some(first) = zones.first() {
                s.active_zone_id.set(first.id);
            }
            s.zones.set(zones.clone());
            rerender_preview(s);

            let job = RenderJob {
                svc,
                unpainted,
                refs,
                prompt,
                scheme: zones,
                candidates: cands,
                constrain,
                overwrite_notes: false,
            };
            render_painted_preview(state, s, job).await;
        });
    };

    let cands_for_toggle = candidates.clone();
    let toggle_constrain = move |_| {
        let next = !*s.constrain_palette.read();
        s.constrain_palette.set(next);
        resolve_all_zones(s, &cands_for_toggle);
    };

    let send_to_eyedropper = move |_| {
        let zones = s.zones.read();
        if zones.is_empty() {
            return;
        }
        let sampled: Vec<SampledZone> = zones
            .iter()
            .map(|z| SampledZone {
                name: z.name.clone(),
                material: z.source.clone(),
                target_hex: z.color_hex.clone(),
            })
            .collect();
        state.sampled_zones.set(sampled);
        state.notify(locale.tr(
            "Zones du schéma envoyées vers la Pipette / Assistant IA.",
            "Scheme zones sent to Eyedropper / AI Assistant.",
        ));
    };

    let cands_for_proj = candidates.clone();
    let pal_for_proj = palette_name.clone();
    let create_project = move |_| {
        let svc = services.clone();
        let zones = s.zones.read().clone();
        if zones.is_empty() {
            return;
        }
        let cands = cands_for_proj.clone();
        let canvas_opt = s.canvas.read().clone();
        let generated_opt = s.rendered_preview.read().clone();
        let raw_name = s.project_name.read().clone();
        let taken: Vec<String> = state.projects.read().iter().map(|p| p.name.clone()).collect();
        let pal_name_display = pal_for_proj.clone();
        let strength = *s.strength.read();

        spawn(async move {
            let loc = *state.locale.read();
            let base_name = if raw_name.trim().is_empty() {
                loc.tr("Schéma colorisé", "Colorized Scheme").to_string()
            } else {
                raw_name.trim().to_string()
            };
            let groups: Vec<ColourGroup> = zones
                .iter()
                .map(|z| {
                    let base = z.display_rgb();
                    let shadow = Rgb::new(base.r() * 0.42, base.g() * 0.42, base.b() * 0.42);
                    let highlight = Rgb::new(
                        (base.r() + (0.96 - base.r()) * 0.45).min(1.0),
                        (base.g() + (0.94 - base.g()) * 0.45).min(1.0),
                        (base.b() + (0.90 - base.b()) * 0.45).min(1.0),
                    );
                    ColourGroup {
                        name: z.name.clone(),
                        material: z.source.clone(),
                        samples: vec![shadow, base, highlight],
                    }
                })
                .collect();

            let mut synth_pal = Palette::new(pal_name_display);
            synth_pal.paints = cands;
            let pal_ref = if synth_pal.paints.is_empty() {
                None
            } else {
                Some(&synth_pal)
            };

            let Ok(mut plan) = plan_from_sampled(&base_name, pal_ref, &groups, 3, loc) else {
                return;
            };
            plan.system = system;
            let unique = unique_name(&plan.subject, taken.iter().map(String::as_str));
            let mut project = plan.as_project(unique, pal_ref);
            project.system = system;

            let Ok(saved) = svc.projects.save(&project).await else {
                return;
            };
            let Some(pid) = saved.id else { return };

            if let Some(ref canvas) = canvas_opt {
                let preview_map = generated_opt.unwrap_or_else(|| canvas.render(&zones, strength));
                if let Ok(png) = palettier_image::encode_png(&preview_map) {
                    let preview_photo = ProjectPhoto {
                        id: None,
                        data: png,
                        role: PhotoRole::Reference,
                        caption: loc
                            .tr("Aperçu colorisation", "Colorization preview")
                            .to_string(),
                        added_at: Utc::now(),
                    };
                    let _ = svc.projects.add_photo(pid, &preview_photo).await;
                }
                let orig_map = canvas.original_pixel_map();
                if let Ok(orig_png) = palettier_image::encode_png(&orig_map) {
                    let orig_photo = ProjectPhoto {
                        id: None,
                        data: orig_png,
                        role: PhotoRole::Progress,
                        caption: loc
                            .tr("Figurine non peinte", "Unpainted miniature")
                            .to_string(),
                        added_at: Utc::now(),
                    };
                    let _ = svc.projects.add_photo(pid, &orig_photo).await;
                }
            }

            if let Ok(all) = svc.projects.all().await {
                state.projects.set(all);
            }
            state.notify(format!(
                "{} « {} ».",
                loc.tr("Projet créé depuis le schéma :", "Project created from scheme:"),
                saved.name
            ));
            state.section.set(Section::Projects);
        });
    };

    let export_png = move |_| {
        let rendered = if let Some(ref generated) = *s.rendered_preview.read() {
            generated.clone()
        } else {
            let Some(ref canvas) = *s.canvas.read() else {
                return;
            };
            canvas.render(&s.zones.read(), *s.strength.read())
        };
        spawn(async move {
            let loc = *state.locale.read();
            let Ok(png) = palettier_image::encode_png(&rendered) else {
                return;
            };
            if let Some(dest) = rfd::AsyncFileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name("palettier-colorisation.png")
                .save_file()
                .await
                && std::fs::write(dest.path(), png).is_ok()
            {
                state.notify(loc.tr("Aperçu PNG enregistré.", "Preview PNG saved."));
            }
        });
    };

    let cands_for_reseg = candidates.clone();

    rsx! {
        div { class: "u-d-flex u-fd-column u-gap-16",
            // Step 1: Source setup card (unpainted miniature + reference images / text prompt)
            div { class: "card",
                div { class: "grid-2 u-gap-16",
                    div {
                        label { class: "field-label",
                            {locale.tr("1. Photo de la figurine non peinte (sous-couche grise, zénithale ou plastique brut)", "1. Unpainted miniature photo (grey primer, zenithal or bare plastic)")}
                        }
                        div { class: "row u-gap-8 u-mb-10",
                            button {
                                class: "btn-primary",
                                onclick: pick_unpainted,
                                {locale.tr("Charger figurine non peinte…", "Load unpainted miniature…")}
                            }
                            button {
                                class: "btn",
                                onclick: load_demo,
                                {locale.tr("Essayer figurine démo", "Try demo miniature")}
                            }
                            if !s.mini_label.read().is_empty() {
                                span { class: "pill pill-ok", "{s.mini_label}" }
                            }
                        }

                        label { class: "field-label",
                            {locale.tr("Images de référence (optionnel, 1 ou plusieurs)", "Reference images (optional, 1 or more)")}
                        }
                        div { class: "row u-gap-8 u-fwrap-wrap",
                            button {
                                class: "btn",
                                onclick: add_ref_image,
                                {locale.tr("+ Images de référence…", "+ Reference images…")}
                            }
                            for (idx, (rlabel, thumb, _)) in s.ref_photos.read().iter().enumerate() {
                                div { class: "scheme-ref-chip",
                                    img { class: "scheme-ref-thumb", src: "{thumb}", alt: "{rlabel}" }
                                    span { class: "u-fs-11p5", "{rlabel}" }
                                    button {
                                        class: "btn-danger u-p-1-6 u-fs-11",
                                        title: locale.tr("Retirer", "Remove"),
                                        onclick: move |_| {
                                            s.ref_photos.write().remove(idx);
                                        },
                                        "×"
                                    }
                                }
                            }
                        }
                    }

                    div {
                        div { class: "row-between u-ai-center u-mb-4",
                            label { class: "field-label u-m-0",
                                {locale.tr("2. Description du schéma (texte libre FR/EN ou #Hex)", "2. Scheme description (free text FR/EN or #Hex)")}
                            }
                            select {
                                class: "u-fs-11p5 u-p-3-8",
                                aria_label: locale.tr("Préréglages de schéma", "Scheme presets"),
                                onchange: {
                                    let cands = cands_for_reseg.clone();
                                    move |ev| {
                                        if let Ok(idx) = ev.value().parse::<usize>()
                                            && let Some(preset) = SchemePreset::ALL.get(idx)
                                        {
                                            s.prompt_text.set(preset.sample_prompt(locale).to_string());
                                            let refs: Vec<PixelMap> = s
                                                .ref_photos
                                                .read()
                                                .iter()
                                                .map(|(_, _, pm)| pm.clone())
                                                .collect();
                                            let zones = propose_scheme(
                                                &refs,
                                                preset.sample_prompt(locale),
                                                &cands,
                                                *s.constrain_palette.read(),
                                                locale,
                                            );
                                            if let Some(first) = zones.first() {
                                                s.active_zone_id.set(first.id);
                                            }
                                            s.zones.set(zones.clone());
                                            if let Some(ref mut canvas) = *s.canvas.write() {
                                                canvas.auto_segment(&zones);
                                            }
                                            rerender_preview(s);
                                        }
                                    }
                                },
                                option { value: "", {locale.tr("Charger un préréglage…", "Load preset…")} }
                                for (idx, preset) in SchemePreset::ALL.iter().enumerate() {
                                    option { value: "{idx}", "{preset.label(locale)}" }
                                }
                            }
                        }
                        textarea {
                            class: "u-w-100pct u-h-72",
                            placeholder: locale.tr("ex. Visage peau chaude, armure bleu impérial, cape rouge écarlate, or, cuir brun, socle gris", "e.g. Warm skin face, imperial blue armor, scarlet red cloak, gold trim, brown leather, grey base"),
                            value: "{s.prompt_text}",
                            oninput: move |ev| s.prompt_text.set(ev.value()),
                        }
                        div { class: "row-between u-mt-10 u-gap-8 u-fwrap-wrap",
                            label { class: "row u-gap-6 u-cur-pointer u-fs-12",
                                input {
                                    r#type: "checkbox",
                                    checked: *s.constrain_palette.read(),
                                    onchange: toggle_constrain,
                                }
                                span {
                                    {locale.tr("Contraindre aux teintes réalisables de la palette active", "Constrain preview to achievable active palette mixes")}
                                }
                            }
                            div { class: "row u-gap-6 u-fwrap-wrap",
                                button {
                                    class: "btn-primary",
                                    disabled: *s.img_gen_running.read() || *s.ai_running.read(),
                                    title: locale.tr(
                                        "Analyse les références et la description, retrouve les couleurs, puis génère l'aperçu peint avec ces couleurs",
                                        "Analyses references and description, finds the colors, then renders the painted preview with them",
                                    ),
                                    onclick: run_full_proposal,
                                    if *s.img_gen_running.read() {
                                        {locale.tr("Proposition en cours…", "Building proposal…")}
                                    } else {
                                        {locale.tr("✨ Proposition complète", "✨ Full proposal")}
                                    }
                                }
                                button {
                                    class: "btn",
                                    disabled: *s.ai_running.read(),
                                    onclick: run_ai_propose,
                                    if *s.ai_running.read() {
                                        {locale.tr("Analyse IA locale…", "Local AI analyzing…")}
                                    } else {
                                        {locale.tr("🧠 Analyser fig & schéma (IA locale)", "🧠 Local AI sculpt & scheme")}
                                    }
                                }
                                button {
                                    class: "btn",
                                    disabled: *s.img_gen_running.read(),
                                    onclick: run_realistic_render,
                                    {
                                        let backend_tag = match state.image_gen_settings.read().backend {
                                            ImageGenBackend::NativeRust => "Rust candle",
                                            ImageGenBackend::ComfyUi => "ComfyUI",
                                            ImageGenBackend::GeminiImage => "Gemini",
                                        };
                                        if *s.img_gen_running.read() {
                                            format!(
                                                "{} ({backend_tag})…",
                                                locale.tr("Rendu en cours", "Rendering")
                                            )
                                        } else {
                                            format!(
                                                "✨ {} ({backend_tag})",
                                                locale.tr("Aperçu réaliste", "Realistic render")
                                            )
                                        }
                                    }
                                }
                                button {
                                    class: "btn",
                                    onclick: run_propose,
                                    {locale.tr("🪄 Proposer & coloriser", "🪄 Propose & colorize")}
                                }
                            }
                        }
                        if let Some((title, notes)) = s.ai_notes.read().as_ref() {
                            if !notes.trim().is_empty() {
                                div { class: "card-subtle u-mt-8 u-fs-12",
                                    strong { "🧠 {title} : " }
                                    span { "{notes}" }
                                }
                            }
                        }
                    }
                }
            }

            // Step 2: Interactive Preview Canvas + Zone Palette Recipes
            div { class: "grid-2 u-gtc-1p35fr-1fr u-ai-flex-start",
                PreviewPane { s, candidates: candidates.clone(), export_png }
                SchemeZonesPane { s, candidates, palette_name, send_to_eyedropper, create_project }
            }
        }
    }
}

#[component]
fn PreviewPane(
    mut s: ColorSchemeState,
    candidates: Vec<Paint>,
    export_png: EventHandler<Event<MouseData>>,
) -> Element {
    let locale = *use_context::<AppState>().locale.read();
    let canvas_opt = s.canvas.read().clone();
    let orig_uri = s.orig_uri.read().clone();
    let preview_uri = s.preview_uri.read().clone();
    let mode = *s.compare_mode.read();
    let brush_mode = *s.brush_mode.read();
    let brush_radius = *s.brush_radius.read();
    let active_zone_id = *s.active_zone_id.read();
    let split = *s.split_pct.read();
    let strength_pct = (*s.strength.read() * 100.0).round() as i32;

    let disp_w: u32 = match (&canvas_opt, mode) {
        (Some(c), CompareMode::SideBySide) => (c.width as u32).min(300),
        (Some(c), _) => (c.width as u32).min(520),
        (None, _) => 400,
    };

    let on_canvas_click = move |ev: Event<MouseData>| {
        let Some(mut canvas) = s.canvas.write().clone() else {
            return;
        };
        let scale = canvas.width as f64 / (disp_w.max(1) as f64);
        let coords = ev.element_coordinates();
        let px = ((coords.x * scale).round() as isize).clamp(0, canvas.width as isize - 1) as usize;
        let py = ((coords.y * scale).round() as isize).clamp(0, canvas.height as isize - 1) as usize;

        let changed = match brush_mode {
            BrushMode::Fill => canvas.smart_fill(px, py, active_zone_id),
            BrushMode::Brush => canvas.paint_disc(px, py, brush_radius, active_zone_id),
            BrushMode::Erase => canvas.paint_disc(px, py, brush_radius, 0),
        };
        if changed {
            let rendered = canvas.render(&s.zones.read(), *s.strength.read());
            s.canvas.set(Some(canvas));
            s.preview_uri.set(encode_map_uri(&rendered));
        }
    };

    let _ = candidates;

    rsx! {
        div { class: "card",
            div { class: "row-between u-ai-center u-mb-10 u-fwrap-wrap u-gap-8",
                h3 { class: "card-title u-m-0",
                    {locale.tr("Aperçu sur la figurine", "Miniature Preview")}
                }
                div { class: "system-switch",
                    for (m, label_fr, label_en) in [
                        (CompareMode::SideBySide, "Avant | Après", "Before | After"),
                        (CompareMode::SplitSlider, "Curseur", "Split slider"),
                        (CompareMode::PreviewOnly, "Aperçu seul", "Preview only"),
                    ] {
                        button {
                            class: if mode == m { "toggle-chip active" } else { "toggle-chip" },
                            onclick: move |_| s.compare_mode.set(m),
                            {locale.tr(label_fr, label_en)}
                        }
                    }
                }
            }

            if let (Some(orig), Some(prev)) = (orig_uri, preview_uri) {
                // Painting & glaze tuning toolbar
                div { class: "card-subtle u-mb-12 u-d-flex u-fd-column u-gap-8",
                    div { class: "row-between u-ai-center u-fwrap-wrap u-gap-8",
                        div { class: "row u-gap-6",
                            for (bm, label) in [
                                (BrushMode::Fill, locale.tr("🪄 Remplir zone", "🪄 Fill region")),
                                (BrushMode::Brush, locale.tr("🖌️ Pinceau", "🖌️ Brush")),
                                (BrushMode::Erase, locale.tr("🩹 Gomme", "🩹 Erase")),
                            ] {
                                button {
                                    class: if brush_mode == bm { "btn-primary u-p-4-10 u-fs-12" } else { "btn u-p-4-10 u-fs-12" },
                                    onclick: move |_| s.brush_mode.set(bm),
                                    "{label}"
                                }
                            }
                            if brush_mode != BrushMode::Fill {
                                select {
                                    class: "u-fs-11p5 u-p-3-8",
                                    value: "{brush_radius}",
                                    onchange: move |ev| {
                                        if let Ok(r) = ev.value().parse::<usize>() {
                                            s.brush_radius.set(r);
                                        }
                                    },
                                    option { value: "6", selected: brush_radius == 6, {locale.tr("Fin (6 px)", "Fine (6 px)")} }
                                    option { value: "12", selected: brush_radius == 12, {locale.tr("Moyen (12 px)", "Medium (12 px)")} }
                                    option { value: "24", selected: brush_radius == 24, {locale.tr("Large (24 px)", "Large (24 px)")} }
                                }
                            }
                        }
                        div { class: "row u-gap-6",
                            button {
                                class: "btn u-p-4-10 u-fs-12",
                                onclick: move |_| {
                                    if let Some(ref mut c) = *s.canvas.write() {
                                        c.auto_segment(&s.zones.read());
                                    }
                                    rerender_preview(s);
                                },
                                {locale.tr("Re-segmenter", "Auto re-segment")}
                            }
                            button {
                                class: "btn u-p-4-10 u-fs-12",
                                onclick: move |ev| export_png.call(ev),
                                {locale.tr("Exporter PNG…", "Export PNG…")}
                            }
                        }
                    }

                    div { class: "row u-gap-12 u-ai-center",
                        span { class: "u-fs-12 u-fw-600",
                            {locale.tr("Intensité du glacis :", "Glaze strength:")} " {strength_pct}%"
                        }
                        input {
                            r#type: "range",
                            min: "35",
                            max: "100",
                            value: "{strength_pct}",
                            oninput: move |ev| {
                                if let Ok(v) = ev.value().parse::<f64>() {
                                    s.strength.set(v / 100.0);
                                    rerender_preview(s);
                                }
                            },
                        }
                        span { class: "muted u-fs-11p5",
                            {locale.tr("Cliquez sur la figurine pour peindre la zone sélectionnée.", "Click on the miniature to tint with the selected zone.")}
                        }
                    }
                }

                match mode {
                    CompareMode::SideBySide => rsx! {
                        div { class: "grid-2 u-gap-12",
                            div { class: "scheme-canvas-frame",
                                div { class: "u-fs-11p5 u-fw-650 u-mb-4 muted", {locale.tr("Avant (non peinte)", "Before (unpainted)")} }
                                img {
                                    class: "scheme-canvas-img",
                                    style: "width: {disp_w}px;",
                                    src: "{orig}",
                                }
                            }
                            div { class: "scheme-canvas-frame",
                                div { class: "u-fs-11p5 u-fw-650 u-mb-4 u-c-accent", {locale.tr("Après (cliquable)", "After (interactive)")} }
                                img {
                                    class: "scheme-canvas-img interactive",
                                    style: "width: {disp_w}px;",
                                    src: "{prev}",
                                    onclick: on_canvas_click,
                                }
                            }
                        }
                    },
                    CompareMode::SplitSlider => rsx! {
                        div { class: "u-d-flex u-fd-column u-ai-center u-gap-8",
                            div { class: "row u-gap-10 u-ai-center",
                                span { class: "u-fs-12 muted", {locale.tr("Avant", "Before")} }
                                input {
                                    r#type: "range",
                                    min: "0",
                                    max: "100",
                                    value: "{split}",
                                    oninput: move |ev| {
                                        if let Ok(v) = ev.value().parse::<u32>() {
                                            s.split_pct.set(v);
                                        }
                                    },
                                }
                                span { class: "u-fs-12 u-c-accent u-fw-650", {locale.tr("Après", "After")} " ({split}%)" }
                            }
                            div {
                                class: "scheme-split-wrap",
                                style: "width: {disp_w}px;",
                                img {
                                    class: "scheme-canvas-img interactive",
                                    style: "width: {disp_w}px;",
                                    src: "{prev}",
                                    onclick: on_canvas_click,
                                }
                                div {
                                    class: "scheme-split-before",
                                    style: "width: {split}%;",
                                    img {
                                        class: "scheme-canvas-img",
                                        style: "width: {disp_w}px;",
                                        src: "{orig}",
                                    }
                                }
                                div {
                                    class: "scheme-split-divider",
                                    style: "left: {split}%;",
                                }
                            }
                        }
                    },
                    CompareMode::PreviewOnly => rsx! {
                        div { class: "scheme-canvas-frame u-d-flex u-jc-center",
                            img {
                                class: "scheme-canvas-img interactive",
                                style: "width: {disp_w}px;",
                                src: "{prev}",
                                onclick: on_canvas_click,
                            }
                        }
                    },
                }
            } else {
                div { class: "card-subtle u-ta-center u-p-36-20",
                    p { class: "muted",
                        {locale.tr("Chargez une photo de figurine non peinte (ou cliquez sur « Essayer figurine démo »), saisissez votre schéma ou ajoutez une image de référence, puis lancez la colorisation.", "Load an unpainted miniature photo (or click “Try demo miniature”), enter a scheme prompt or attach a reference image, and run colorization.")}
                    }
                }
            }
        }
    }
}

#[component]
fn SchemeZonesPane(
    mut s: ColorSchemeState,
    candidates: Vec<Paint>,
    palette_name: String,
    send_to_eyedropper: EventHandler<Event<MouseData>>,
    create_project: EventHandler<Event<MouseData>>,
) -> Element {
    let state = use_context::<AppState>();
    let locale = *state.locale.read();
    let zones = s.zones.read().clone();
    let active_id = *s.active_zone_id.read();

    rsx! {
        div { class: "card",
            div { class: "row-between u-ai-center u-mb-10",
                div {
                    h3 { class: "card-title u-m-0",
                        {locale.tr("Schéma proposé & recettes", "Proposed Scheme & Recipes")}
                    }
                    div { class: "muted u-fs-11p5", "{palette_name}" }
                }
                button {
                    class: "btn u-p-4-10 u-fs-12",
                    onclick: {
                        let cands = candidates.clone();
                        move |_| {
                            let next_id = s.zones.read().iter().map(|z| z.id).max().unwrap_or(0).saturating_add(1);
                            let mut z = SchemeZone {
                                id: next_id,
                                name: format!("Zone {next_id}"),
                                raw_hex: "#8C6248".to_string(),
                                color_hex: "#8C6248".to_string(),
                                source: locale.tr("Personnalisée", "Custom").to_string(),
                                mix: None,
                            };
                            z.resolve_with_palette(&cands, *s.constrain_palette.read());
                            s.zones.write().push(z);
                            s.active_zone_id.set(next_id);
                        }
                    },
                    {locale.tr("+ Zone", "+ Zone")}
                }
            }

            if zones.is_empty() {
                p { class: "muted u-fs-12p5",
                    {locale.tr("Cliquez sur « Proposer & coloriser » pour générer les zones du schéma.", "Click “Propose & colorize” to build the scheme zones.")}
                }
            } else {
                div { class: "u-d-flex u-fd-column u-gap-8 u-mb-14",
                    for (idx, zone) in zones.iter().enumerate() {
                        {
                            let zid = zone.id;
                            let is_active = active_id == zid;
                            let target_hex = zone.color_hex.clone();
                            let raw_hex = zone.raw_hex.clone();
                            let mix_opt = zone.mix.clone();
                            let cands_color = candidates.clone();
                            let mixer_hex = target_hex.clone();
                            rsx! {
                                div {
                                    class: if is_active { "scheme-zone-row active" } else { "scheme-zone-row" },
                                    onclick: move |_| s.active_zone_id.set(zid),
                                    div { class: "row-between u-gap-8 u-mb-4",
                                        div { class: "row u-gap-8 u-ai-center",
                                            input {
                                                r#type: "color",
                                                value: "{raw_hex}",
                                                title: locale.tr("Ajuster la teinte", "Adjust hue"),
                                                onclick: move |ev| ev.stop_propagation(),
                                                oninput: move |ev| {
                                                    let new_hex = ev.value();
                                                    let constrain = *s.constrain_palette.read();
                                                    if let Some(z) = s.zones.write().get_mut(idx) {
                                                        z.raw_hex = new_hex;
                                                        z.resolve_with_palette(&cands_color, constrain);
                                                    }
                                                    rerender_preview(s);
                                                },
                                            }
                                            ColorSwatch { hex: target_hex.clone(), size: 22 }
                                            input {
                                                r#type: "text",
                                                class: "u-w-140 u-p-3-7 u-fs-12p5 u-fw-650",
                                                value: "{zone.name}",
                                                onclick: move |ev| ev.stop_propagation(),
                                                oninput: move |ev| {
                                                    if let Some(z) = s.zones.write().get_mut(idx) {
                                                        z.name = ev.value();
                                                    }
                                                },
                                            }
                                        }
                                        div { class: "row u-gap-4 u-ai-center",
                                            button {
                                                class: "btn u-p-2-7 u-fs-11",
                                                title: locale.tr("Ouvrir cette teinte dans le Mélangeur", "Send to Mixer"),
                                                onclick: move |ev| {
                                                    ev.stop_propagation();
                                                    open_in_mixer(state, mixer_hex.clone());
                                                },
                                                {locale.tr("Mélangeur →", "Mixer →")}
                                            }
                                            button {
                                                class: "btn-danger u-p-2-7 u-fs-11",
                                                title: locale.tr("Supprimer cette zone", "Delete zone"),
                                                onclick: move |ev| {
                                                    ev.stop_propagation();
                                                    s.zones.write().remove(idx);
                                                    if let Some(ref mut c) = *s.canvas.write() {
                                                        for px in &mut c.zone_mask {
                                                            if *px == zid {
                                                                *px = 0;
                                                            }
                                                        }
                                                    }
                                                    rerender_preview(s);
                                                },
                                                "×"
                                            }
                                        }
                                    }
                                    div { class: "row-between u-fs-11p5 u-gap-6",
                                        if let Some(mix) = mix_opt {
                                            div { class: "row u-gap-6 u-ai-center",
                                                DeltaEBadge { delta_e: mix.delta_e }
                                                span { class: "muted", "{mix.describe(locale)}" }
                                            }
                                        } else {
                                            span { class: "muted", "{zone.source} · {target_hex}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Bridge actions to Eyedropper & Projects
                div { class: "card-subtle u-d-flex u-fd-column u-gap-8",
                    label { class: "field-label u-m-0",
                        {locale.tr("Exporter le schéma vers l'atelier", "Send scheme to workshop")}
                    }
                    input {
                        r#type: "text",
                        class: "u-w-100pct",
                        placeholder: locale.tr("Nom du projet (ex. Capitaine Ultramarine)", "Project name (e.g. Imperial Captain)"),
                        value: "{s.project_name}",
                        oninput: move |ev| s.project_name.set(ev.value()),
                    }
                    div { class: "row u-gap-8 u-fwrap-wrap",
                        button {
                            class: "btn",
                            onclick: move |ev| send_to_eyedropper.call(ev),
                            {locale.tr("Envoyer à la Pipette", "Send to Eyedropper")}
                        }
                        button {
                            class: "btn-primary",
                            onclick: move |ev| create_project.call(ev),
                            {locale.tr("+ Créer le Projet avec cet aperçu", "+ Create Project with preview")}
                        }
                    }
                }
            }
        }
    }
}
