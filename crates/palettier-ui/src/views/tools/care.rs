//! Studio care guides: sable brushes and varnish.

use crate::state::AppState;
use dioxus::prelude::*;
use palettier_domain::miniature::VarnishFinish;

#[derive(Clone, Copy)]
pub(super) struct CareState {
    varnish: Signal<VarnishFinish>,
}

impl CareState {
    pub(super) fn new() -> Self {
        Self {
            varnish: Signal::new(VarnishFinish::UltraMatte),
        }
    }
}

#[component]
pub(super) fn BrushCare() -> Element {
    let state = use_context::<AppState>();
    let locale = *state.locale.read();
    let rules = [
        (
            locale.tr("Ne jamais tremper la virole", "Never submerge the ferrule"),
            locale.tr("L'essence sans odeur remonte par capillarité sous la bague en métal et dissout la colle qui tient les poils.", "Spirits creep inside the metal ferrule and dissolve the glue that holds the hair."),
        ),
        (
            locale.tr("Rincer à l'huile, laver au savon", "Rinse in oil, wash with soap"),
            locale.tr("En fin de séance, essuyez le pinceau, rincez-le dans un peu d'huile ou d'essence, puis lavez-le au savon (Masters Brush Cleaner, savon de Marseille) jusqu'à ce que la mousse reste blanche.", "At the end of a session, wipe the brush, rinse it in a little oil or spirits, then wash it with soap (Masters Brush Cleaner, olive oil soap) until the lather stays white."),
        ),
        (
            locale.tr("Reformer la pointe", "Reshape the tip"),
            locale.tr("Laissez un peu de savon dans le poil et reformez la pointe entre les doigts : elle sèche en gardant sa forme.", "Leave a little soap in the hair and reshape the tip between your fingers: it dries holding its shape."),
        ),
        (
            locale.tr("Sécher à plat ou tête en bas", "Dry flat or tip down"),
            locale.tr("Jamais pointe en haut : l'eau ou le solvant descendrait dans la virole.", "Never tip up: water or solvent would run down into the ferrule."),
        ),
        (
            locale.tr("Un pinceau par usage", "One brush per job"),
            locale.tr("Gardez vos meilleures martres pour les détails et utilisez des pinceaux synthétiques usés pour le brossage à sec, les pigments et le vernis.", "Keep your best sables for details and use worn synthetics for drybrushing, pigments and varnish."),
        ),
    ];

    rsx! {
        div { class: "card",
            ol { class: "guide-list",
                for (title, body) in rules {
                    li {
                        strong { "{title}" }
                        p { class: "muted", "{body}" }
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn VarnishStudio() -> Element {
    let state = use_context::<AppState>();
    let mut selected_varnish = use_context::<CareState>().varnish;
    let locale = *state.locale.read();

    rsx! {
        div { class: "grid-2 u-gtc-1fr-1p25fr",
            div { class: "card",
                h3 { class: "card-title", {locale.tr("Choisir le vernis", "Choose the varnish")} }
                p { class: "muted u-fs-12 u-mb-14",
                    {locale.tr("L'alliance acrylique et huile crée des disparités de brillance. Le vernis final scelle et harmonise l'ensemble de la figurine.", "Mixing acrylics and oils causes uneven shine. The final varnish unifies the entire miniature.")}
                }

                div { class: "u-d-flex u-fd-column u-gap-8",
                    for v in VarnishFinish::ALL {
                        {
                            let is_sel = *selected_varnish.read() == v;
                            rsx! {
                                div {
                                    class: if is_sel { "card-subtle active" } else { "card-subtle" },
                                    style: if is_sel { "border-color: var(--accent); cursor: pointer; padding: 10px;" } else { "cursor: pointer; padding: 10px;" },
                                    onclick: move |_| selected_varnish.set(v),
                                    div { class: "u-fw-700 u-fs-13", "{v.label(locale)}" }
                                }
                            }
                        }
                    }
                }
            }

            div { class: "card",
                {
                    let v = *selected_varnish.read();
                    rsx! {
                        h3 { class: "card-title", "{v.label(locale)}" }
                        div { class: "card-subtle u-fs-13p5 u-lh-1p5 u-mb-16",
                            "{v.description_i18n(locale)}"
                        }

                        div { class: "card-subtle",
                            div { class: "u-fw-700 u-fs-12p5 u-mb-6",
                                {locale.tr("💡 Conseil de pro pour figurines de concours :", "💡 Competition Miniature Pro Tip:")}
                            }
                            p { class: "muted u-m-0 u-fs-12 u-lh-1p45",
                                {locale.tr(
                                    "Appliquez un vernis Ultra-Mat (AK Ultra Matte) à l'aérographe sur toute la figurine pour tuer les reflets et sublimer les fondus. Puis, repassez au pinceau fin avec un vernis brillant pur UNIQUEMENT sur les yeux, lentilles de visée et sang frais.",
                                    "Airbrush an Ultra-Matte varnish over the entire miniature to kill gloss and maximize contrast. Then, selectively brush pure gloss varnish ONLY on eye lenses, cockpit glass, and fresh gore."
                                )}
                            }
                        }
                    }
                }
            }
        }
    }
}
