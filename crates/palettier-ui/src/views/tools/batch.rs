//! Squad mother mixes: how much base mix a whole batch of miniatures needs.

use crate::state::AppState;
use dioxus::prelude::*;
use palettier_domain::miniature::{BatchMotherMixCalculator, MiniatureScale};

#[derive(Clone, Copy)]
pub(super) struct BatchState {
    mother_mix_scale: Signal<MiniatureScale>,
    mother_mix_count: Signal<u32>,
    mother_mix_full_coverage: Signal<bool>,
}

impl BatchState {
    pub(super) fn new() -> Self {
        Self {
            mother_mix_scale: Signal::new(MiniatureScale::Scale32mm),
            mother_mix_count: Signal::new(10),
            mother_mix_full_coverage: Signal::new(true),
        }
    }
}

#[component]
pub(super) fn BatchMotherMix() -> Element {
    let state = use_context::<AppState>();
    let BatchState { mut mother_mix_scale, mut mother_mix_count, mut mother_mix_full_coverage } =
        use_context::<BatchState>();
    let locale = *state.locale.read();

    rsx! {
        div { class: "u-d-flex u-fd-column u-gap-16",
            div { class: "card",
                div { class: "row-between u-mb-12 u-ai-center",
                    h3 { class: "card-title u-m-0",
                        "🏺 ", {locale.tr("Quantités à préparer", "Amounts to prepare")}
                    }
                    span { class: "pill pill-accent",
                        {locale.tr("Volumes en Noisettes & Pots Scellés", "Hazelnut Volumes & Sealed Pots")}
                    }
                }
                p { class: "muted u-mt-0 u-fs-13",
                    {locale.tr(
                        "Préparer un mélange mère en amont garantit une teinte 100% identique sur toute une armée de figurines. Calculez exactement le volume de pâte nécessaire et découvrez les astuces pour le garder frais plusieurs semaines.",
                        "Mixing a mother mix beforehand ensures identical uniform color across an entire army. Compute the exact paste volume needed and tips to keep it usable for weeks."
                    )}
                }

                div { class: "grid-3 u-gap-14 u-mb-16",
                    div { class: "card-subtle",
                        label { class: "u-fw-700 u-fs-12p5 u-d-block u-mb-6",
                            {locale.tr("Échelle des figurines :", "Miniature Scale:")}
                        }
                        select {
                            class: "input",
                            value: "{mother_mix_scale.read().label(locale)}",
                            onchange: move |ev: Event<FormData>| {
                                for s in MiniatureScale::ALL {
                                    if s.label(locale) == ev.value() {
                                        mother_mix_scale.set(s);
                                        break;
                                    }
                                }
                            },
                            for s in MiniatureScale::ALL {
                                option { value: "{s.label(locale)}", "{s.label(locale)}" }
                            }
                        }
                    }

                    div { class: "card-subtle",
                        label { class: "u-fw-700 u-fs-12p5 u-d-block u-mb-6",
                            {locale.tr("Nombre de figurines : ", "Number of models: ")},
                            "{mother_mix_count}"
                        }
                        input {
                            r#type: "range",
                            min: "1",
                            max: "60",
                            value: "{mother_mix_count}",
                            oninput: move |ev: Event<FormData>| {
                                if let Ok(v) = ev.value().parse::<u32>() {
                                    mother_mix_count.set(v);
                                }
                            }
                        }
                    }

                    div { class: "card-subtle",
                        label { class: "u-fw-700 u-fs-12p5 u-d-block u-mb-6",
                            {locale.tr("Surface couverte :", "Covered Surface:")}
                        }
                        button {
                            class: if *mother_mix_full_coverage.read() { "btn-primary" } else { "btn" },
                            class: "u-w-100pct",
                            onclick: move |_| {
                                let cur = *mother_mix_full_coverage.read();
                                mother_mix_full_coverage.set(!cur);
                            },
                            if *mother_mix_full_coverage.read() {
                                "{locale.tr(\"🛡️ Couverture Intégrale (Blindage/Cape)\", \"🛡️ Full Coverage (Armor/Cape)\")}"
                            } else {
                                "{locale.tr(\"✨ Ombres / Rehauts Ciblés\", \"✨ Targeted Shadows / Highlights\")}"
                            }
                        }
                    }
                }

                {
                    let req = BatchMotherMixCalculator::calculate(*mother_mix_scale.read(), *mother_mix_count.read(), *mother_mix_full_coverage.read(), locale);
                    rsx! {
                        div { class: "card-subtle u-bl-4-solid-accent u-p-16",
                            div { class: "row-between u-ai-center u-mb-12",
                                span { class: "u-fw-750 u-fs-14 u-c-accent",
                                    "📊 ", {locale.tr("Volume Total Requis :", "Total Volume Needed:")}
                                }
                                div { class: "row u-gap-8 u-fwrap-wrap",
                                    span { class: "pill pill-accent", "{req.volume_ml:.2} ml" }
                                    span { class: "pill", "~{req.hazelnuts} ", {locale.tr("noisettes", "hazelnut dabs")} }
                                    span { class: "pill", "{req.matchstick_heads} ", {locale.tr("têtes d'allumette", "matchstick heads")} }
                                }
                            }

                            div { class: "u-fs-13 u-lh-1p5 u-mb-12",
                                "{req.advice}"
                            }

                            div { class: "u-d-grid u-gtc-repeat-3-1fr u-gap-10 u-mt-10 u-pt-12 u-bt-1-solid-border",
                                div { class: "card u-bg-bg u-ta-center",
                                    div { class: "muted u-fs-11", {locale.tr("Palette Ouverte", "Open Palette")} }
                                    div { class: "u-fw-750 u-fs-14 u-mt-2", "~{req.open_palette_hours} h" }
                                }
                                div { class: "card u-bg-bg u-ta-center",
                                    div { class: "muted u-fs-11", {locale.tr("Godet Hermétique", "Sealed Pot")} }
                                    div { class: "u-fw-750 u-fs-14 u-mt-2 u-c-accent", "{req.airtight_pot_days} jours" }
                                }
                                div { class: "card u-bg-bg u-ta-center",
                                    div { class: "muted u-fs-11", {locale.tr("Congélateur (-18°C)", "Freezer (-18°C)")} }
                                    div { class: "u-fw-750 u-fs-14 u-mt-2 u-c-h3b82f6", "{req.freezer_days} jours" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
