//! Monochrome `16×16` SVG icons for shell navigation and UI controls.

use crate::state::Section;
use dioxus::prelude::*;

/// Shared `16×16` stroke SVG wrapper preserving `currentColor` inheritance.
#[component]
fn Svg16(class: Option<String>, children: Element) -> Element {
    let cls = class.unwrap_or_else(|| "ui-icon".to_string());
    rsx! {
        svg {
            class: "{cls}",
            width: "16",
            height: "16",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            {children}
        }
    }
}

/// Magnifying glass icon for search and command triggers.
#[component]
pub fn IconSearch(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "11", cy: "11", r: "7" }
            path { d: "m21 21-4.3-4.3" }
        }
    }
}

/// Sun icon for Light theme selection.
#[component]
pub fn IconSun(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "12", cy: "12", r: "4" }
            path { d: "M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41" }
        }
    }
}

/// Crescent moon icon for Dark theme selection.
#[component]
pub fn IconMoon(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            path { d: "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" }
        }
    }
}

/// Split-circle / contrast icon for Neutral Graphite theme selection.
#[component]
pub fn IconContrast(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "12", cy: "12", r: "9" }
            path { d: "M12 3v18M12 8l5-3M12 13l7-4M12 18l5-3" }
        }
    }
}

/// Crosshair / HUD icon for the compact bench mode toggle.
#[component]
pub fn IconTarget(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "12", cy: "12", r: "9" }
            circle { cx: "12", cy: "12", r: "3" }
            path { d: "M12 2v3M12 19v3M2 12h3M19 12h3" }
        }
    }
}

/// Globe icon for language toggle.
#[component]
pub fn IconGlobe(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "12", cy: "12", r: "9" }
            path { d: "M3 12h18M12 3a14.5 14.5 0 0 0 0 18M12 3a14.5 14.5 0 0 1 0 18" }
        }
    }
}

/// Gear icon for Settings and calibration.
#[component]
pub fn IconSettings(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "12", cy: "12", r: "3" }
            path { d: "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" }
        }
    }
}

/// Left chevron icon for sidebar collapse or back actions.
#[component]
pub fn IconChevronLeft(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            path { d: "m15 18-6-6 6-6" }
        }
    }
}

/// Right chevron icon for sidebar expand or step-forward actions.
#[component]
pub fn IconChevronRight(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            path { d: "m9 18 6-6-6-6" }
        }
    }
}

/// Close (`×`) icon for drawers, modals, and clear buttons.
#[component]
pub fn IconClose(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            path { d: "M18 6 6 18M6 6l12 12" }
        }
    }
}

/// Plus icon for creation drawers and add buttons.
#[component]
pub fn IconPlus(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            path { d: "M12 5v14M5 12h14" }
        }
    }
}

/// Checkmark circle icon for success toast notices.
#[component]
pub fn IconCheck(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "12", cy: "12", r: "9" }
            path { d: "m9 12 2 2 4-4" }
        }
    }
}

/// Alert circle icon for warning or error toast notices.
#[component]
pub fn IconAlert(class: Option<String>) -> Element {
    rsx! {
        Svg16 { class,
            circle { cx: "12", cy: "12", r: "9" }
            path { d: "M12 8v4M12 16h.01" }
        }
    }
}

/// Crisp `16×16` SVG icon mapped to each application [`Section`].
#[component]
pub fn SectionIcon(section: Section, class: Option<String>) -> Element {
    match section {
        Section::Today => rsx! {
            Svg16 { class,
                circle { cx: "12", cy: "12", r: "4" }
                path { d: "M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2" }
            }
        },
        Section::Projects => rsx! {
            Svg16 { class,
                path { d: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" }
            }
        },
        Section::Palettes => rsx! {
            Svg16 { class,
                circle { cx: "13.5", cy: "6.5", r: ".5" }
                circle { cx: "17.5", cy: "10.5", r: ".5" }
                circle { cx: "8.5", cy: "7.5", r: ".5" }
                circle { cx: "6.5", cy: "12.5", r: ".5" }
                path { d: "M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2Z" }
            }
        },
        Section::Mixer => rsx! {
            Svg16 { class,
                path { d: "M10 2v7.31M14 9.3V2M8.5 2h7M14 9.3a6.5 6.5 0 1 1-4 0M5.52 16h12.96" }
            }
        },
        Section::Eyedropper => rsx! {
            Svg16 { class,
                path { d: "m2 22 1-1h3l9-9M3 21v-3l9-9M15 6l3.4-3.4a2.1 2.1 0 1 1 3 3L18 9l.4.4a2.1 2.1 0 1 1-3 3l-3.8-3.8a2.1 2.1 0 1 1 3-3l.4.4Z" }
            }
        },
        Section::Assistant => rsx! {
            Svg16 { class,
                path { d: "M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0Z" }
            }
        },
        Section::Effects => rsx! {
            Svg16 { class,
                path { d: "M14.5 17.5 3 6V3h3l11.5 11.5M13 19l6-6M16 16l4 4M19 21l2-2" }
            }
        },
        Section::Guides => rsx! {
            Svg16 { class,
                path { d: "M2 4h6a4 4 0 0 1 4 4v13a3 3 0 0 0-3-3H2zM22 4h-6a4 4 0 0 0-4 4v13a3 3 0 0 1 3-3h7z" }
            }
        },
        Section::Catalog => rsx! {
            Svg16 { class,
                path { d: "M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20" }
            }
        },
        Section::Drying => rsx! {
            Svg16 { class,
                circle { cx: "12", cy: "12", r: "9" }
                path { d: "M12 7v5l3 3" }
            }
        },
        Section::Recipes => rsx! {
            Svg16 { class,
                path { d: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01" }
            }
        },
        Section::Settings => rsx! {
            IconSettings { class }
        },
    }
}

/// Bespoke brand emblem for Palettier (palette, pigment wells, and Kolinsky brush).
#[component]
pub fn AppLogo() -> Element {
    rsx! {
        svg {
            class: "app-logo-svg",
            view_box: "0 0 64 64",
            width: "36",
            height: "36",
            fill: "none",
            defs {
                linearGradient { id: "pal-bg", x1: "8", y1: "4", x2: "56", y2: "60", gradient_units: "userSpaceOnUse",
                    stop { offset: "0%", stop_color: "#2B211B" }
                    stop { offset: "55%", stop_color: "#1D1714" }
                    stop { offset: "100%", stop_color: "#120E0C" }
                }
                linearGradient { id: "pal-rim", x1: "6", y1: "6", x2: "58", y2: "58", gradient_units: "userSpaceOnUse",
                    stop { offset: "0%", stop_color: "#F0B878", stop_opacity: "0.55" }
                    stop { offset: "100%", stop_color: "#8C4F28", stop_opacity: "0.25" }
                }
                linearGradient { id: "pal-board", x1: "14", y1: "14", x2: "50", y2: "52", gradient_units: "userSpaceOnUse",
                    stop { offset: "0%", stop_color: "#FAF4EA" }
                    stop { offset: "65%", stop_color: "#EFE4D2" }
                    stop { offset: "100%", stop_color: "#D8C5A8" }
                }
                linearGradient { id: "pal-wood", x1: "34", y1: "26", x2: "56", y2: "8", gradient_units: "userSpaceOnUse",
                    stop { offset: "0%", stop_color: "#B06633" }
                    stop { offset: "100%", stop_color: "#E6A968" }
                }
            }
            rect { x: "2", y: "2", width: "60", height: "60", rx: "15", fill: "url(#pal-bg)", stroke: "url(#pal-rim)", stroke_width: "1.5" }
            circle { cx: "31", cy: "33", r: "20", fill: "#E2A05F", fill_opacity: "0.08" }
            path {
                fill: "url(#pal-board)",
                stroke: "#B68B5E",
                stroke_opacity: "0.45",
                stroke_width: "1",
                d: "M 31 12 C 43.2 12 52 19.8 52 30.2 C 52 36.2 48.2 39.2 44.2 39.2 C 41.2 39.2 39.8 40.9 40.4 43.4 C 41.1 46.4 39.2 51.2 32.5 51.8 C 20.6 52.8 11.5 44.1 11.5 32.2 C 11.5 20.4 20.2 12 31 12 Z",
            }
            ellipse { cx: "32.2", cy: "44.2", rx: "3.5", ry: "2.7", fill: "#1A1411", stroke: "#B68B5E", stroke_opacity: "0.5", stroke_width: "0.9" }
            circle { cx: "19.5", cy: "34.5", r: "3.7", fill: "#E3A535" }
            circle { cx: "18.6", cy: "33.5", r: "1.1", fill: "#FFF4D6", fill_opacity: "0.65" }
            circle { cx: "22.8", cy: "23.2", r: "3.7", fill: "#CC4B37" }
            circle { cx: "21.9", cy: "22.2", r: "1.1", fill: "#FFD9D2", fill_opacity: "0.65" }
            circle { cx: "33.2", cy: "19.2", r: "3.7", fill: "#2A9D8F" }
            circle { cx: "32.3", cy: "18.2", r: "1.1", fill: "#D4F5EF", fill_opacity: "0.65" }
            circle { cx: "43.5", cy: "24.2", r: "3.5", fill: "#2E649B" }
            circle { cx: "42.7", cy: "23.3", r: "1.0", fill: "#CFE5FA", fill_opacity: "0.65" }
            g { stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M 33 35 L 52.5 15.5", stroke: "#1A1411", stroke_opacity: "0.22", stroke_width: "4.2" }
                path { d: "M 37.5 30 L 53.5 14", stroke: "url(#pal-wood)", stroke_width: "3.6" }
                path { d: "M 33.8 33.7 L 37.5 30", stroke: "#E9CFA2", stroke_width: "3.2" }
                path { d: "M 28.8 38.8 C 30.2 35.6 32.1 33.6 34.4 33.1 L 34.9 33.6 C 34.2 35.8 32.1 37.5 28.8 38.8 Z", fill: "#462F24" }
                path { d: "M 28.8 38.8 C 29.6 37.0 30.6 35.8 31.8 35.2 L 32.4 35.8 C 31.6 37.0 30.4 38.0 28.8 38.8 Z", fill: "#CC4B37" }
            }
        }
    }
}
