//! The mixer: a free bench on the left, the inverse Kubelka-Munk solver on the right.

use palettier_i18n::ErrorText;
use super::mixer_solver::{GamutMapCard, MixerSolverCard};
use crate::actions::mixer::{self, BenchMix};
use crate::state::{AppServices, AppState};
use crate::theme::{ColorSwatch, DeltaEBadge, PaintSwatch, SectionHeader};
use dioxus::prelude::*;
use palettier_ai::MixAdvice;
use palettier_domain::color::{Rgb, delta_e_2000};
use palettier_domain::mix::{MixResult, MixSuggestion, PaintPart};
use palettier_domain::paint::{Paint, PaintSystem};

#[component]
pub fn MixerView() -> Element {
    let state = use_context::<AppState>();

    let locale = *state.locale.read();
    // Oil and acrylic never mix: the mixer only offers paints of the working system.
    let system = *state.paint_system.read();
    let all_paints = mixer::paints_of_system(&state.paints.read(), system);
    let palettes = mixer::palettes_of_system(&state.palettes.read(), system);
    let target_hex = state.mixer_target_hex.read().clone();

    // Left panel: Freeform bench simulator (ColorMixService::mix)
    let brands = mixer::brands(&all_paints);
    let sim_brand = use_signal(|| brands.first().cloned().unwrap_or_default());
    let mut sim_paint_idx = use_signal(|| 0usize);
    let sim_parts_input = use_signal(|| 1.0_f64);
    let manual_parts = use_signal(Vec::<PaintPart>::new);
    let save_mix_name = use_signal(String::new);

    // Right panel: Inverse Kubelka-Munk solver
    let scope_idx = use_signal(|| 0usize); // 0..N = Palette, 9998 = In stock, 9999 = Full catalog
    let max_paints = use_signal(|| 3usize);
    let mut suggestions = use_signal(Vec::<MixSuggestion>::new);

    use_effect(use_reactive!(|system| {
        let _ = system;
        suggestions.set(Vec::new());
        sim_paint_idx.set(0);
    }));

    let effective_brand = {
        let current = sim_brand();
        if brands.iter().any(|b| b == &current) {
            current
        } else {
            brands.first().cloned().unwrap_or_default()
        }
    };
    let brand_paints = mixer::paints_of_brand(&all_paints, &effective_brand);
    let effective_paint_idx = sim_paint_idx().min(brand_paints.len().saturating_sub(1));
    let effective_scope = {
        let raw = scope_idx();
        if raw < mixer::SCOPE_IN_STOCK && palettes.get(raw).is_none() {
            0
        } else {
            raw
        }
    };

    let current_mix_result = {
        let parts_snapshot = manual_parts.read().clone();
        if parts_snapshot.is_empty() {
            None
        } else {
            palettier_domain::mix::mix_paints(&parts_snapshot).ok()
        }
    };

    rsx! {
        div {
            SectionHeader {
                title: locale.tr("Mélangeur & Simulateur Kubelka-Munk", "Kubelka-Munk Mixer & Simulator").to_string(),
                subtitle: locale.tr(
                    "Composez librement une recette en parts à gauche (avec répartition en volume vs poids pigmentaire), ou laissez le solveur Kubelka-Munk trouver le dosage optimal à droite.",
                    "Freely compose a part-based recipe on the left (comparing volume share vs pigment strength), or let the inverse Kubelka-Munk solver find optimal ratios on the right."
                ).to_string(),
                actions: None
            }

            div { class: "grid-2",
                // Left column: Bench simulator (ColorMixService::mix)
                div {
                    MixerBenchCard {
                        brands,
                        brand_paints,
                        mix: current_mix_result.clone(),
                        effective_brand,
                        effective_paint_idx,
                        sim_brand,
                        sim_paint_idx,
                        sim_parts_input,
                        manual_parts,
                    }

                    // Simulated mix result card
                    if let Some(res) = current_mix_result {
                        MixerResultCard { res, target_hex: target_hex.clone(), manual_parts, save_mix_name }
                    }
                }

                // Right column: Inverse Kubelka-Munk solver
                div {
                    MixerSolverCard {
                        system,
                        catalog_paints: state.paints.read().clone(),
                        palettes: palettes.clone(),
                        all_paints: all_paints.clone(),
                        target_hex: target_hex.clone(),
                        effective_scope,
                        scope_idx,
                        max_paints,
                        suggestions,
                        manual_parts,
                    }

                    // CIELAB Chromatic Gamut Map (a* / b*)
                    GamutMapCard {
                        gamut_paints: mixer::gamut_paints(&palettes, effective_scope, &manual_parts.read(), &all_paints),
                        target_hex: target_hex.clone(),
                        best_achieved: suggestions().first().map(|s| s.color.to_hex()),
                    }

                    // Specialized Local AI Mix Chemist (palettier-mix)
                    MixAiAdvisorCard {
                        system,
                        target_hex: target_hex.clone(),
                        suggestions,
                        manual_parts,
                        scope_paints: mixer::gamut_paints(&palettes, effective_scope, &manual_parts.read(), &all_paints),
                    }
                }
            }
        }
    }
}

/// The bench: pick tubes by brand, dose them, and read their volume and pigment shares.
#[component]
fn MixerBenchCard(
    brands: Vec<String>,
    brand_paints: Vec<Paint>,
    mix: Option<MixResult>,
    effective_brand: String,
    effective_paint_idx: usize,
    sim_brand: Signal<String>,
    sim_paint_idx: Signal<usize>,
    sim_parts_input: Signal<f64>,
    manual_parts: Signal<Vec<PaintPart>>,
) -> Element {
    let state = use_context::<AppState>();
    let locale = *state.locale.read();

    rsx! {
        div { class: "card",
            div { class: "row-between u-mb-10",
                h3 { class: "card-title u-m-0",
                    {locale.tr("Composition du mélange sur la palette", "Palette Mix Composition")}
                }
                if !manual_parts.read().is_empty() {
                    button {
                        class: "btn",
                        onclick: move |_| manual_parts.set(Vec::new()),
                        {locale.tr("Vider la paillasse", "Clear bench")}
                    }
                }
            }

            div { class: "card-subtle u-mb-12",
                div { class: "row",
                    select {
                        class: "u-w-155",
                        value: "{effective_brand}",
                        onchange: move |e| {
                            sim_brand.set(e.value());
                            sim_paint_idx.set(0);
                        },
                        for b in &brands {
                            option { value: "{b}", "{b}" }
                        }
                    }
                    select {
                        class: "u-flex-1 u-minw-180",
                        value: "{effective_paint_idx}",
                        onchange: move |e| {
                            if let Ok(i) = e.value().parse::<usize>() {
                                sim_paint_idx.set(i);
                            }
                        },
                        for (i, pt) in brand_paints.iter().enumerate() {
                            option {
                                value: "{i}",
                                selected: effective_paint_idx == i,
                                "{pt.name} ({pt.hex_color})"
                            }
                        }
                    }
                    input {
                        r#type: "number",
                        class: "u-w-68",
                        min: "0.5",
                        max: "20",
                        step: "0.5",
                        value: "{sim_parts_input}",
                        oninput: move |e| {
                            if let Ok(v) = e.value().parse::<f64>() {
                                sim_parts_input.set(v.max(0.5));
                            }
                        }
                    }
                    button {
                        class: "btn-primary",
                        onclick: {
                            let bp = brand_paints.clone();
                            move |_| {
                                if let Some(pt) = bp.get(effective_paint_idx).cloned() {
                                    let dose = *sim_parts_input.read();
                                    let list = mixer::add_to_bench(&manual_parts.read(), pt, dose);
                                    manual_parts.set(list);
                                }
                            }
                        },
                        {locale.tr("+ Ajouter", "+ Add")}
                    }
                }
            }

            if manual_parts.read().is_empty() {
                p { class: "muted u-p-14-4",
                    {locale.tr("Ajoutez des tubes ci-dessus ou cliquez sur « ← Simuler » en face d'une recette suggérée à droite pour simuler le mélange.", "Add tubes above or click '← Simulate' next to a suggested recipe on the right to simulate the mix.")}
                }
            } else {
                table { class: "data-table",
                    thead {
                        tr {
                            th { {locale.tr("Peinture", "Paint")} }
                            th { "Parts" }
                            th { "Volume" }
                            th { {locale.tr("Poids dans la couleur", "Pigment Weight")} }
                            th { "" }
                        }
                    }
                    tbody {
                        for (idx, part) in manual_parts.read().clone().into_iter().enumerate() {
                            {
                                let comp = mix.as_ref().and_then(|r| r.components.get(idx));
                                rsx! {
                                    BenchRow {
                                        idx,
                                        part,
                                        vol_pct: comp.map(|c| c.volume_share * 100.0).unwrap_or(0.0),
                                        pig_pct: comp.map(|c| c.pigment_share * 100.0).unwrap_or(0.0),
                                        manual_parts,
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// One tube on the bench, with its dose and its shares.
#[component]
fn BenchRow(
    idx: usize,
    part: PaintPart,
    vol_pct: f64,
    pig_pct: f64,
    manual_parts: Signal<Vec<PaintPart>>,
) -> Element {
    rsx! {
        tr {
            td {
                div { class: "row",
                    PaintSwatch {
                        masstone_hex: part.paint.hex_color.clone(),
                        tint_hex: part.paint.tint_hex.clone(),
                        width: 28,
                        height: 20,
                    }
                    div {
                        div { class: "u-fw-600", "{part.paint.name}" }
                        div { class: "muted u-fs-11", "{part.paint.brand}" }
                    }
                }
            }
            td {
                div { class: "row",
                    button {
                        class: "btn",
                        class: "u-p-2-7",
                        onclick: move |_| {
                            let list = mixer::nudge_part(&manual_parts.read(), idx, -0.5);
                            manual_parts.set(list);
                        },
                        "−"
                    }
                    span { class: "mono", "{part.parts:.1}" }
                    button {
                        class: "btn",
                        class: "u-p-2-7",
                        onclick: move |_| {
                            let list = mixer::nudge_part(&manual_parts.read(), idx, 0.5);
                            manual_parts.set(list);
                        },
                        "+"
                    }
                }
            }
            td {
                div { class: "mono", "{vol_pct:.0} %" }
                div { class: "share-bar-bg",
                    div { class: "share-bar-fill", style: "width: {vol_pct:.0}%;" }
                }
            }
            td {
                div { class: "mono", "{pig_pct:.0} %" }
                div { class: "share-bar-bg",
                    div { class: "share-bar-fill", style: "width: {pig_pct:.0}%;" }
                }
            }
            td {
                button {
                    class: "btn-danger",
                    onclick: move |_| {
                        let mut list = manual_parts.read().clone();
                        if idx < list.len() {
                            list.remove(idx);
                            manual_parts.set(list);
                        }
                    },
                    "✕"
                }
            }
        }
    }
}

/// The simulated mix against the target, and laying it on the palette.
#[component]
fn MixerResultCard(
    res: MixResult,
    target_hex: String,
    manual_parts: Signal<Vec<PaintPart>>,
    save_mix_name: Signal<String>,
) -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let locale = *state.locale.read();

    let res_hex = res.hex();
    let gap_to_target = Rgb::of_hex(&target_hex)
        .map(|t| delta_e_2000(t, res.color))
        .unwrap_or(0.0);
    let pigs = res.pigments.iter().cloned().collect::<Vec<_>>().join(", ");
    let recipe_desc = mixer::bench_recipe(&manual_parts.read());

    rsx! {
        div { class: "card",
            h3 { class: "card-title", {locale.tr("Résultat du mélange simulé", "Simulated Mix Result")} }
            div { class: "row-between u-mb-12",
                div { class: "row",
                    div {
                        div { class: "muted u-fs-10p5 u-mb-3",
                            {locale.tr("Obtenu", "Achieved")}
                        }
                        ColorSwatch { hex: res_hex.clone(), size: 68 }
                    }
                    div {
                        div { class: "muted u-fs-10p5 u-mb-3",
                            {locale.tr("Cible", "Target")}
                        }
                        ColorSwatch { hex: target_hex.clone(), size: 68 }
                    }
                    div { class: "u-ml-8",
                        div { class: "mono u-fs-20 u-fw-700", "{res_hex}" }
                        div { class: "row u-mt-4",
                            DeltaEBadge { delta_e: gap_to_target }
                            span { class: "pill", {locale.tr("Séchage : ", "Drying: ")}, "{res.drying_class.label(locale)}" }
                        }
                        div { class: "muted mono u-mt-5 u-fs-11p5",
                            "Pigments: {pigs}"
                        }
                    }
                }
            }

            for w in &res.warnings {
                div { class: "card-subtle u-bc-pill-warn-border u-mb-8 u-fs-12",
                    "• {w}"
                }
            }

            div { class: "row u-mt-10",
                input {
                    r#type: "text",
                    class: "u-flex-1",
                    placeholder: locale.tr("Nom pour poser ce mélange sur la palette (ex. Ombre chaude)…", "Name to place this mix on the palette (e.g. Warm Shadow)…"),
                    value: "{save_mix_name}",
                    oninput: move |e| save_mix_name.set(e.value())
                }
                button {
                    class: "btn-primary",
                    onclick: {
                        let svc = services.clone();
                        let hex_to_save = res_hex.clone();
                        let dc = res.drying_class;
                        let rec_str = recipe_desc.clone();
                        move |_| {
                            let loc = *state.locale.read();
                            let mix = BenchMix {
                                name: save_mix_name(),
                                hex_color: hex_to_save.clone(),
                                recipe: rec_str.clone(),
                                drying_class: dc,
                                system: *state.paint_system.peek(),
                                workshop: *state.workshop.read(),
                            };
                            let svc = svc.clone();
                            spawn(async move {
                                if let Ok(all) = mixer::place_bench_mix(&svc, mix, loc).await {
                                    state.mixes.set(all);
                                    save_mix_name.set(String::new());
                                    state.notify(loc.tr("Mélange posé sur la palette (suivi dans Aujourd'hui).", "Mix placed on palette (tracked in Today)."));
                                }
                            });
                        }
                    },
                    {locale.tr("+ Poser sur la palette", "+ Place on palette")}
                }
            }
        }
    }
}

/// Optional specialized local AI insight on pigment chemistry (`palettier-mix`).
#[component]
fn MixAiAdvisorCard(
    system: PaintSystem,
    target_hex: String,
    suggestions: Signal<Vec<MixSuggestion>>,
    manual_parts: Signal<Vec<PaintPart>>,
    scope_paints: Vec<Paint>,
) -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let locale = *state.locale.read();
    let mut running = use_signal(|| false);
    let mut advice = use_signal(|| None::<MixAdvice>);

    let ask_ai = move |_| {
        if *running.read() {
            return;
        }
        let target = Rgb::of_hex(&target_hex).unwrap_or(Rgb::new(128.0, 128.0, 128.0));
        let sugs = suggestions.read().clone();
        let bench = manual_parts.read().clone();
        let pal = scope_paints.clone();
        let svc = services.clone();
        running.set(true);

        spawn(async move {
            let loc = *state.locale.read();
            state.start_busy(
                loc.tr("Analyse chimie des pigments", "Pigment Chemistry Analysis"),
                loc.tr(
                    "Consultation du modèle palettier-mix…",
                    "Consulting specialized palettier-mix model…",
                ),
                None,
            );
            let res = svc
                .mix_advisor
                .advise(target, system, &sugs, &bench, &pal, loc)
                .await;
            running.set(false);
            state.stop_busy();
            match res {
                Ok(a) => advice.set(Some(a)),
                Err(e) => state.notify_error(e.message(loc)),
            }
        });
    };

    let can_analyze = !suggestions.read().is_empty() || !manual_parts.read().is_empty();

    rsx! {
        div { class: "card u-mt-12",
            div { class: "row-between u-ai-center u-gap-8 u-fwrap-wrap",
                div {
                    h3 { class: "card-title u-m-0",
                        {locale.tr("Conseil chimie des pigments (IA locale)", "Pigment Chemistry Advisor (Local AI)")}
                    }
                    p { class: "muted u-fs-11p5 u-mt-2",
                        {locale.tr("Analyse opacité, pouvoir colorant, ombres/lumières sans boue et dilution (modèle palettier-mix).", "Evaluates opacity, tinting strength, clean shadow/highlight pairs & dilution (palettier-mix).")}
                    }
                }
                button {
                    class: "btn",
                    disabled: *running.read() || !can_analyze,
                    onclick: ask_ai,
                    if *running.read() {
                        {locale.tr("Analyse…", "Analyzing…")}
                    } else {
                        {locale.tr("🧠 Analyser ce mélange", "🧠 Analyze mixture")}
                    }
                }
            }

            if let Some(ref a) = *advice.read() {
                div { class: "u-d-flex u-fd-column u-gap-6 u-mt-10 u-fs-12",
                    div { class: "card-subtle",
                        strong { {locale.tr("Verdict : ", "Verdict: ")} }
                        span { "{a.verdict}" }
                    }
                    div { class: "card-subtle",
                        strong { {locale.tr("Pigments & opacité : ", "Pigment chemistry: ")} }
                        span { "{a.pigment_chemistry}" }
                    }
                    div { class: "grid-2",
                        div { class: "card-subtle",
                            strong { {locale.tr("Ombres propres : ", "Clean shadows: ")} }
                            span { "{a.shadow_recipe}" }
                        }
                        div { class: "card-subtle",
                            strong { {locale.tr("Éclaircissement : ", "Clean highlights: ")} }
                            span { "{a.highlight_recipe}" }
                        }
                    }
                    div { class: "card-subtle",
                        strong { {locale.tr("Dilution & pose : ", "Dilution & application: ")} }
                        span { "{a.consistency_tip}" }
                    }
                }
            }
        }
    }
}
