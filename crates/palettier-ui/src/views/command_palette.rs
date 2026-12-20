use crate::icons::{IconClose, IconSearch, SectionIcon};
use crate::views::tools::Tool;
use crate::state::{AppState, Section};
use crate::theme::ColorSwatch;
use dioxus::prelude::*;
use palettier_domain::paint::PaintSystem;

#[component]
pub fn CommandPaletteModal() -> Element {
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();
    let mut search = use_signal(String::new);
    let term = search.read().to_lowercase().trim().to_string();

    let all_paints = state.paints.read().clone();
    // Every screen, then every tool, as "Section › Tool".
    let mut entries: Vec<(String, Section, Option<Tool>)> = Vec::new();
    for section in Section::ALL {
        entries.push((section.label(locale).to_string(), section, None));
        let tools = Tool::of(section);
        if tools.len() > 1 {
            for tool in tools {
                entries.push((
                    format!("{} › {}", section.label(locale), tool.tab_label(locale)),
                    section,
                    Some(tool),
                ));
            }
        }
    }
    let matching_tools: Vec<_> = entries
        .into_iter()
        .filter(|(title, _, tool)| {
            term.is_empty()
                || title.to_lowercase().contains(&term)
                || tool.is_some_and(|t| {
                    t.label(locale).to_lowercase().contains(&term)
                        || t.blurb(locale).to_lowercase().contains(&term)
                })
        })
        .take(8)
        .collect();

    let matches = |sys: PaintSystem| -> Vec<_> {
        all_paints
            .iter()
            .filter(|p| {
                p.system == sys
                    && !term.is_empty()
                    && (p.name.to_lowercase().contains(&term)
                        || p.brand.to_lowercase().contains(&term))
            })
            .take(6)
            .cloned()
            .collect()
    };
    let matching_acrylics = matches(PaintSystem::Acrylic);
    let matching_oils = matches(PaintSystem::Oil);

    rsx! {
        div {
            class: "modal-backdrop",
            class: "u-bg-rgba-0-0-0-0p65 u-pos-fixed u-inset-0 u-z-9999 u-d-flex u-ai-flex-start u-jc-center u-pt-8vh",
            onclick: move |_| state.command_palette_open.set(false),

            div {
                class: "card",
                class: "u-w-640 u-maxw-92vw u-maxh-82vh u-oy-auto u-sh-0-20-40-rgba-0-0-0-0p4 u-b-1p5-solid-accent",
                onclick: move |ev| ev.stop_propagation(),

                div { class: "row-between u-ai-center u-mb-12 u-bb-1-solid-border-main u-pb-8",
                    div { class: "row u-gap-8 u-ai-center",
                        span { class: "nav-icon", IconSearch {} }
                        strong { class: "u-fs-15", {locale.tr("Recherche", "Search")} }
                    }
                    div { class: "row u-gap-8 u-ai-center",
                        span { class: "pill", {locale.tr("Échap pour fermer", "Esc to close")} }
                        button {
                            class: "icon-btn",
                            title: locale.tr("Fermer (Échap)", "Close (Esc)"),
                            onclick: move |_| state.command_palette_open.set(false),
                            IconClose {}
                        }
                    }
                }

                div { class: "cmd-search-wrap u-mb-14",
                    input {
                        class: "input u-fs-14p5 u-p-10-14 u-w-100pct",
                        placeholder: locale.tr("Rechercher un écran, un outil, une peinture…", "Search a screen, a tool, a paint…"),
                        autofocus: true,
                        value: "{search}",
                        oninput: move |ev| search.set(ev.value()),
                    }
                    if !search.read().is_empty() {
                        button {
                            class: "cmd-search-clear",
                            title: locale.tr("Effacer", "Clear"),
                            onclick: move |_| search.set(String::new()),
                            IconClose {}
                        }
                    }
                }

                if !matching_tools.is_empty() {
                    div { class: "u-fw-700 u-fs-11 u-tt-uppercase u-ls-0p5 u-c-text-dim u-mb-6",
                        {locale.tr("Écrans & outils", "Screens & tools")}
                    }
                    div { class: "u-d-flex u-fd-column u-gap-4 u-mb-14",
                        for (title, sec, tool) in matching_tools {
                            button {
                                class: "card-subtle",
                                class: "u-ta-left u-p-8-12 u-cur-pointer u-d-flex u-jc-space-between u-ai-center u-b-none u-w-100pct",
                                onclick: move |_| {
                                    match tool {
                                        Some(tool) => state.open_tool(tool),
                                        None => state.section.set(sec),
                                    }
                                    state.command_palette_open.set(false);
                                },
                                div { class: "row u-gap-8 u-ai-center",
                                    span { class: "nav-icon", SectionIcon { section: sec } }
                                    span { class: "u-fw-600 u-fs-13", "{title}" }
                                }
                                span { class: "nav-shortcut", "{sec.shortcut()}" }
                            }
                        }
                    }
                }

                if !matching_acrylics.is_empty() {
                    div { class: "u-fw-700 u-fs-11 u-tt-uppercase u-ls-0p5 u-c-accent u-mb-6",
                        {locale.tr("Acryliques (ouvre le mélangeur)", "Acrylics (opens the mixer)")}
                    }
                    div { class: "u-d-flex u-fd-column u-gap-4 u-mb-14",
                        for acr in matching_acrylics {
                            {
                                let hex = acr.hex_color.clone();
                                rsx! {
                                    button {
                                        class: "card-subtle",
                                        class: "u-ta-left u-p-8-12 u-cur-pointer u-d-flex u-jc-space-between u-ai-center u-b-none u-w-100pct",
                                        onclick: {
                                            let h = hex.clone();
                                            move |_| {
                                                state.mixer_target_hex.set(h.clone());
                                                state.section.set(Section::Mixer);
                                                state.command_palette_open.set(false);
                                            }
                                        },
                                        div { class: "row u-gap-10 u-ai-center",
                                            ColorSwatch { hex: hex.clone(), size: 22 }
                                            div {
                                                strong { class: "u-fs-13", "{acr.name}" }
                                                span { class: "muted u-fs-11 u-ml-8", "{acr.brand}" }
                                            }
                                        }
                                        span { class: "pill pill-accent", "{hex}" }
                                    }
                                }
                            }
                        }
                    }
                }

                if !matching_oils.is_empty() {
                    div { class: "u-fw-700 u-fs-11 u-tt-uppercase u-ls-0p5 u-c-text-dim u-mb-6",
                        {locale.tr("Huiles (ouvre le mélangeur)", "Oils (open the mixer)")}
                    }
                    div { class: "u-d-flex u-fd-column u-gap-4",
                        for oil in matching_oils {
                            {
                                let hex = oil.color().to_hex();
                                rsx! {
                                    button {
                                        class: "card-subtle",
                                        class: "u-ta-left u-p-8-12 u-cur-pointer u-d-flex u-jc-space-between u-ai-center u-b-none u-w-100pct",
                                        onclick: {
                                            let h = hex.clone();
                                            move |_| {
                                                state.mixer_target_hex.set(h.clone());
                                                state.section.set(Section::Mixer);
                                                state.command_palette_open.set(false);
                                            }
                                        },
                                        div { class: "row u-gap-10 u-ai-center",
                                            ColorSwatch { hex: hex.clone(), size: 22 }
                                            div {
                                                strong { class: "u-fs-13", "{oil.name}" }
                                                span { class: "muted u-fs-11 u-ml-8", "{oil.brand}" }
                                            }
                                        }
                                        span { class: "pill", "{hex}" }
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
