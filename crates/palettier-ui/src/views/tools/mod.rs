#![forbid(unsafe_code)]

//! The painter's tools, and the host that shows them as tabs inside their section.
//!
//! A [`Tool`] belongs to one sidebar [`Section`]: Effects (NMM, OSL, weathering…), Drying &
//! mediums, Recipes, Guides, and the extra tabs of Palettes and the AI Assistant. The first
//! tool of some sections is that section's own screen (the drying calculator, the recipe
//! book…). The tools' state is created once for the whole studio and shared by context, so a
//! tool keeps what was typed in it while the painter visits another one.

mod batch;
mod care;
mod color_scheme;
mod consistency;
mod drying;
mod glaze;
mod harmonies;
mod nmm;
mod osl;
mod palette_layout;
mod pigments;
mod pin_wash;
mod shared;
mod solvents;
mod vehicle;
mod weathering;

use super::color::AssistantView;
use super::reference::{DryingView, RecipesView};
use super::workshop::PalettesView;
use crate::state::{AppState, Section};
use crate::theme::SectionHeader;
use dioxus::prelude::*;
use palettier_domain::i18n::Locale;
use palettier_domain::paint::PaintSystem;
use shared::{active_candidates, working_palettes};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    // Palettes
    PaletteBook,
    Harmonies,
    PaletteLayout,
    // AI assistant
    PaintingPlan,
    SchemePreview,
    // Effects
    Nmm,
    Osl,
    Weathering,
    Vehicle,
    PinWash,
    Glaze,
    Pigments,
    SpecialEffects,
    // Drying & mediums
    DryingCalculator,
    Consistency,
    WetOnWet,
    PaletteFreshness,
    HeatBox,
    // Recipes
    RecipeBook,
    MotherMix,
    // Guides
    Varnish,
    Solvents,
    BrushCare,
}

impl Tool {
    pub const ALL: [Self; 23] = [
        Self::PaletteBook,
        Self::Harmonies,
        Self::PaletteLayout,
        Self::PaintingPlan,
        Self::SchemePreview,
        Self::Nmm,
        Self::Osl,
        Self::Weathering,
        Self::Vehicle,
        Self::PinWash,
        Self::Glaze,
        Self::Pigments,
        Self::SpecialEffects,
        Self::DryingCalculator,
        Self::Consistency,
        Self::WetOnWet,
        Self::PaletteFreshness,
        Self::HeatBox,
        Self::RecipeBook,
        Self::MotherMix,
        Self::Varnish,
        Self::Solvents,
        Self::BrushCare,
    ];

    /// The sidebar section the tool lives in.
    pub fn section(self) -> Section {
        match self {
            Self::PaletteBook | Self::Harmonies | Self::PaletteLayout => Section::Palettes,
            Self::PaintingPlan | Self::SchemePreview => Section::Assistant,
            Self::Nmm
            | Self::Osl
            | Self::Weathering
            | Self::Vehicle
            | Self::PinWash
            | Self::Glaze
            | Self::Pigments
            | Self::SpecialEffects => Section::Effects,
            Self::DryingCalculator
            | Self::Consistency
            | Self::WetOnWet
            | Self::PaletteFreshness
            | Self::HeatBox => Section::Drying,
            Self::RecipeBook | Self::MotherMix => Section::Recipes,
            Self::Varnish | Self::Solvents | Self::BrushCare => Section::Guides,
        }
    }

    /// The tools of `section`, in tab order (empty for a single-screen section).
    pub fn of(section: Section) -> Vec<Self> {
        Self::ALL.into_iter().filter(|t| t.section() == section).collect()
    }

    /// Short name, on the tab.
    pub fn tab_label(self, locale: Locale) -> &'static str {
        match self {
            Self::PaletteBook => locale.tr("Mes palettes", "My palettes"),
            Self::Harmonies => locale.tr("Harmonies", "Harmonies"),
            Self::PaletteLayout => locale.tr("Disposition", "Layout"),
            Self::PaintingPlan => locale.tr("Plan de peinture", "Painting plan"),
            Self::SchemePreview => locale.tr("Schéma sur figurine", "Scheme on a miniature"),
            Self::Nmm => locale.tr("Métal (NMM)", "Metal (NMM)"),
            Self::Osl => locale.tr("Lumière (OSL)", "Light (OSL)"),
            Self::Weathering => locale.tr("Usure", "Weathering"),
            Self::Vehicle => locale.tr("Véhicules", "Vehicles"),
            Self::PinWash => locale.tr("Jus dans les creux", "Pin wash"),
            Self::Glaze => locale.tr("Glacis", "Glaze"),
            Self::Pigments => locale.tr("Pigments", "Pigments"),
            Self::SpecialEffects => locale.tr("Sang & glace", "Blood & ice"),
            Self::DryingCalculator => locale.tr("Temps de séchage", "Drying times"),
            Self::Consistency => locale.tr("Consistance", "Consistency"),
            Self::WetOnWet => locale.tr("Fondu dans le frais", "Wet-on-wet"),
            Self::PaletteFreshness => locale.tr("Fraîcheur de la palette", "Palette freshness"),
            Self::HeatBox => locale.tr("Boîte chauffante", "Heat box"),
            Self::RecipeBook => locale.tr("Séquences de couches", "Layer sequences"),
            Self::MotherMix => locale.tr("Mélanges mères d'escouade", "Squad mother mixes"),
            Self::Varnish => locale.tr("Vernis", "Varnish"),
            Self::Solvents => locale.tr("Solvants & décapage", "Solvents & stripping"),
            Self::BrushCare => locale.tr("Pinceaux", "Brushes"),
        }
    }

    /// Page title of a tool that has no screen of its own.
    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Nmm => locale.tr("Métal non métallique (NMM)", "Non-metallic metal (NMM)"),
            Self::Osl => locale.tr("Source de lumière (OSL)", "Light source (OSL)"),
            Self::Weathering => locale.tr("Usure & salissures", "Weathering & grime"),
            Self::Vehicle => locale.tr("Jus & filtres pour véhicules", "Vehicle washes & filters"),
            Self::PinWash => locale.tr("Jus dans les creux", "Pin wash"),
            Self::Glaze => locale.tr("Glacis sur sous-couche zénithale", "Glaze over a zenithal undercoat"),
            Self::Pigments => locale.tr("Pigments secs & fixateurs", "Dry pigments & fixers"),
            Self::SpecialEffects => locale.tr("Sang, glace & effets", "Blood, ice & effects"),
            Self::Consistency => locale.tr("Consistance & gouttes de médium", "Consistency & medium drops"),
            Self::WetOnWet => locale.tr("Fondu dans le frais", "Wet-on-wet blending"),
            Self::PaletteFreshness => locale.tr("Fraîcheur de la palette", "Palette freshness"),
            Self::HeatBox => locale.tr("Boîte chauffante", "Heat box curing"),
            Self::MotherMix => locale.tr("Mélanges mères d'escouade", "Squad mother mixes"),
            Self::Harmonies => locale.tr("Harmonies de couleurs", "Colour harmonies"),
            Self::PaletteLayout => locale.tr("Disposition de la palette", "Palette layout"),
            Self::SchemePreview => locale.tr("Schéma sur figurine", "Scheme on a miniature"),
            Self::Varnish => locale.tr("Vernis", "Varnish"),
            Self::Solvents => locale.tr("Solvants & décapage", "Solvents & stripping"),
            Self::BrushCare => locale.tr("Entretien des pinceaux", "Brush care"),
            Self::PaletteBook => locale.tr("Palettes", "Palettes"),
            Self::PaintingPlan => locale.tr("Plan de peinture", "Painting plan"),
            Self::DryingCalculator => locale.tr("Temps de séchage", "Drying times"),
            Self::RecipeBook => locale.tr("Recettes", "Recipes"),
        }
    }

    /// One line saying what the tool answers, under its title.
    pub fn blurb(self, locale: Locale) -> &'static str {
        match self {
            Self::Nmm => locale.tr("Les cinq tons d'un or, d'un acier ou d'un cuivre peints sans peinture métallique.", "The five tones of gold, steel or copper painted without metallic paint."),
            Self::Osl => locale.tr("Les couleurs de la lueur projetée par une source de lumière.", "The colours of the glow cast by a light source."),
            Self::Weathering => locale.tr("Poussière, boue, rouille, huile fraîche : teinte et façon de poser.", "Dust, mud, rust, fresh oil: tone and how to apply it."),
            Self::Vehicle => locale.tr("Filtres et jus pour blindés et véhicules.", "Filters and washes for armour and vehicles."),
            Self::PinWash => locale.tr("Dosage et temps de retrait d'un jus dans les creux.", "Ratio and wipe-back time of a wash in the recesses."),
            Self::Glaze => locale.tr("Ce que donne un glacis transparent sur une sous-couche zénithale.", "What a transparent glaze looks like over a zenithal undercoat."),
            Self::Pigments => locale.tr("Pigments en poudre et leur fixation.", "Powder pigments and how to fix them."),
            Self::SpecialEffects => locale.tr("Sang frais, sang séché, glace, slime : recettes et pose.", "Fresh and dried blood, ice, slime: recipes and application."),
            Self::Consistency => locale.tr("Combien de gouttes de médium pour un glacis, une crème ou une pâte.", "How many drops of medium for a glaze, a cream or a paste."),
            Self::WetOnWet => locale.tr("Deux consistances fondent-elles bien l'une dans l'autre ?", "Do two consistencies blend well into each other?"),
            Self::PaletteFreshness => locale.tr("Combien de temps les mélanges restent travaillables sur la palette.", "How long mixes stay workable on the palette."),
            Self::HeatBox => locale.tr("Accélérer le séchage de l'huile par la chaleur, sans déformer le plastique.", "Speed up oil drying with heat without warping plastic."),
            Self::MotherMix => locale.tr("Quelle quantité de mélange de base préparer pour toute une escouade.", "How much base mix to prepare for a whole squad."),
            Self::Harmonies => locale.tr("Complémentaires et analogues calculées sur les tubes de la palette.", "Complementary and analogous colours computed from the palette's tubes."),
            Self::PaletteLayout => locale.tr("Où placer chaque tube sur la palette pour garder des mélanges propres.", "Where to place each tube on the palette to keep mixes clean."),
            Self::SchemePreview => locale.tr("Tester un schéma (images de référence ou texte) sur une figurine non peinte et en tirer les mélanges.", "Preview a scheme (reference images or text) over an unpainted miniature and extract the mixes."),
            Self::Varnish => locale.tr("Mat, satiné ou brillant : quand et comment vernir.", "Matt, satin or gloss: when and how to varnish."),
            Self::Solvents => locale.tr("Quel solvant sur quel matériau, et comment décaper sans abîmer.", "Which solvent on which material, and how to strip safely."),
            Self::BrushCare => locale.tr("Nettoyer et faire durer les pinceaux en martre.", "Clean and preserve sable brushes."),
            Self::PaletteBook | Self::PaintingPlan | Self::DryingCalculator | Self::RecipeBook => "",
        }
    }

    /// The tool is its section's own screen, which draws its own header.
    pub fn is_screen(self) -> bool {
        matches!(
            self,
            Self::PaletteBook | Self::PaintingPlan | Self::DryingCalculator | Self::RecipeBook
        )
    }

    /// The tool computes mixes from the tubes of a palette chosen above it.
    pub fn uses_palette(self) -> bool {
        matches!(
            self,
            Self::Nmm
                | Self::Osl
                | Self::Weathering
                | Self::Vehicle
                | Self::PinWash
                | Self::Glaze
                | Self::Pigments
                | Self::SpecialEffects
                | Self::Harmonies
                | Self::SchemePreview
        )
    }

    /// Tools that only make sense in oil: curing, open time, wet-on-wet, oil consistency.
    pub fn is_oil_only(self) -> bool {
        matches!(
            self,
            Self::HeatBox
                | Self::Harmonies
                | Self::Consistency
                | Self::Glaze
                | Self::WetOnWet
                | Self::PaletteFreshness
        )
    }
}

/// The palette the tools compute their mixes from (an index in the working palettes, or
/// [`ALL_IN_STOCK`]).
#[derive(Clone, Copy)]
struct ToolPalette(Signal<usize>);

const ALL_IN_STOCK: usize = usize::MAX;

/// Creates the state of every tool, once, for the whole studio.
pub fn provide_tool_states() {
    use_context_provider(|| ToolPalette(Signal::new(0)));
    use_context_provider(nmm::NmmState::new);
    use_context_provider(pin_wash::PinWashState::new);
    use_context_provider(drying::DryingState::new);
    use_context_provider(weathering::WeatheringState::new);
    use_context_provider(care::CareState::new);
    use_context_provider(batch::BatchState::new);
    use_context_provider(osl::OslState::new);
    use_context_provider(solvents::SolventsState::new);
    use_context_provider(pigments::PigmentsState::new);
    use_context_provider(harmonies::HarmoniesState::new);
    use_context_provider(consistency::ConsistencyState::new);
    use_context_provider(glaze::GlazeState::new);
    use_context_provider(palette_layout::PaletteLayoutState::new);
    use_context_provider(vehicle::VehicleState::new);
    use_context_provider(color_scheme::ColorSchemeState::new);
}

/// A section made of several tools: the tabs, then the open tool.
#[component]
pub fn ToolHost(section: Section) -> Element {
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();
    let system = *state.paint_system.read();
    let tools = Tool::of(section);
    let Some(active) = state.active_tool(section) else {
        return rsx! {};
    };

    rsx! {
        if tools.len() > 1 {
            nav { class: "tool-tabs", aria_label: "{section.label(locale)}",
                for tool in tools {
                    button {
                        class: if tool == active { "tool-tab active" } else { "tool-tab" },
                        onclick: move |_| state.open_tool(tool),
                        "{tool.tab_label(locale)}"
                        if system == PaintSystem::Acrylic && tool.is_oil_only() {
                            span { class: "pill pill-oil", {locale.tr("huile", "oil")} }
                        }
                    }
                }
            }
        }
        if active.is_screen() {
            {screen(active)}
        } else {
            ToolPage { tool: active }
        }
    }
}

fn screen(tool: Tool) -> Element {
    match tool {
        Tool::PaletteBook => rsx! { PalettesView {} },
        Tool::PaintingPlan => rsx! { AssistantView {} },
        Tool::DryingCalculator => rsx! { DryingView {} },
        _ => rsx! { RecipesView {} },
    }
}

/// A tool without a screen of its own: its title, the palette it computes from, its body.
#[component]
fn ToolPage(tool: Tool) -> Element {
    let state = use_context::<AppState>();
    let ToolPalette(mut selected) = use_context::<ToolPalette>();
    let locale = *state.locale.read();
    let system = *state.paint_system.read();
    let palettes = working_palettes(&state.palettes.read(), system);

    // Clamp to an actual palette when switching systems (e.g. 3 oil palettes -> 2 acrylic
    // palettes) unless the painter explicitly chose the whole drawer.
    let raw = *selected.read();
    let palette_idx = if raw == ALL_IN_STOCK || palettes.is_empty() {
        ALL_IN_STOCK
    } else {
        raw.min(palettes.len() - 1)
    };
    let candidates = active_candidates(&palettes, palette_idx, &state.paints_of_system());
    let palette_name = match palettes.get(palette_idx) {
        Some(palette) => palette.name.clone(),
        None => locale.tr("Tout mon tiroir", "My whole drawer").to_string(),
    };

    let picker = tool.uses_palette().then(|| {
        rsx! {
            label { class: "palette-picker",
                {locale.tr("Mélanges calculés avec", "Mixes computed from")}
                select {
                    class: "input",
                    aria_label: locale.tr("Palette des mélanges", "Palette for the mixes"),
                    value: "{palette_idx}",
                    onchange: move |ev| {
                        if let Ok(idx) = ev.value().parse::<usize>() {
                            selected.set(idx);
                        }
                    },
                    for (idx, pal) in palettes.iter().enumerate() {
                        option {
                            value: "{idx}",
                            selected: palette_idx == idx,
                            "{pal.name} ({pal.paints.len()} tubes)"
                        }
                    }
                    option {
                        value: "{ALL_IN_STOCK}",
                        selected: palette_idx == ALL_IN_STOCK,
                        {locale.tr("Tout mon tiroir", "My whole drawer")}
                    }
                }
                span { class: "pill pill-ok", "{candidates.len()} tubes" }
            }
        }
    });

    rsx! {
        SectionHeader {
            title: tool.label(locale).to_string(),
            subtitle: tool.blurb(locale).to_string(),
            actions: picker,
        }
        if system == PaintSystem::Acrylic && tool.is_oil_only() {
            div { class: "card-subtle u-mb-12 u-bc-var-warning-hc98a2b",
                strong { {locale.tr("Outil propre à l'huile. ", "Oil-only tool. ")} }
                {locale.tr(
                    "Vous travaillez en acrylique : il ne s'applique que si vous terminez la pièce à l'huile sur une base acrylique sèche.",
                    "You are working in acrylic: it only applies if you finish the piece in oil over a dry acrylic base."
                )}
            }
        }
        {tool_body(tool, candidates, palette_name)}
    }
}

/// The body of a tool without a screen of its own.
fn tool_body(tool: Tool, candidates: Vec<palettier_domain::paint::Paint>, palette_name: String) -> Element {
    match tool {
        Tool::Nmm => rsx! { nmm::NmmStudio { candidates, palette_name } },
        Tool::Osl => rsx! { osl::OslEngine { candidates } },
        Tool::Weathering => rsx! { weathering::Weathering { candidates, palette_name } },
        Tool::Vehicle => rsx! { vehicle::VehicleWeathering { candidates } },
        Tool::PinWash => rsx! { pin_wash::PinWash { candidates } },
        Tool::Glaze => rsx! { glaze::GlazePreview { candidates } },
        Tool::Pigments => rsx! { pigments::Pigments { candidates } },
        Tool::SpecialEffects => rsx! { weathering::SpecialEffects { candidates, palette_name } },
        Tool::Consistency => rsx! { consistency::OilConsistency {} },
        Tool::WetOnWet => rsx! { consistency::WetOnWetBlending {} },
        Tool::PaletteFreshness => rsx! { drying::PaletteFreshness {} },
        Tool::HeatBox => rsx! { drying::HeatBox {} },
        Tool::MotherMix => rsx! { batch::BatchMotherMix {} },
        Tool::Harmonies => rsx! { harmonies::OilHarmonies { candidates } },
        Tool::PaletteLayout => rsx! { palette_layout::PaletteLayout {} },
        Tool::SchemePreview => rsx! { color_scheme::ColorSchemeStudio { candidates, palette_name } },
        Tool::Varnish => rsx! { care::VarnishStudio {} },
        Tool::Solvents => rsx! { solvents::SolventsAndStripping {} },
        Tool::BrushCare => rsx! { care::BrushCare {} },
        Tool::PaletteBook | Tool::PaintingPlan | Tool::DryingCalculator | Tool::RecipeBook => {
            screen(tool)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_in_exactly_one_section_and_sections_start_with_their_screen() {
        let total: usize = Section::ALL.iter().map(|s| Tool::of(*s).len()).sum();
        assert_eq!(Tool::ALL.len(), total);
        assert_eq!(Some(&Tool::PaletteBook), Tool::of(Section::Palettes).first());
        assert_eq!(Some(&Tool::PaintingPlan), Tool::of(Section::Assistant).first());
        assert_eq!(Some(&Tool::DryingCalculator), Tool::of(Section::Drying).first());
        assert_eq!(Some(&Tool::RecipeBook), Tool::of(Section::Recipes).first());
        assert!(Tool::of(Section::Today).is_empty());
    }

    #[test]
    fn every_tool_has_a_title_and_a_tab_label() {
        for tool in Tool::ALL {
            for locale in [Locale::Fr, Locale::En] {
                assert!(!tool.tab_label(locale).is_empty(), "{tool:?}");
                assert!(!tool.label(locale).is_empty(), "{tool:?}");
                assert_eq!(tool.is_screen(), tool.blurb(locale).is_empty(), "{tool:?}");
            }
        }
    }

    #[test]
    fn shortcuts_are_unique_and_found_back() {
        for section in Section::ALL {
            let key = section.shortcut().trim_start_matches('⌘');
            assert_eq!(Some(section), Section::from_shortcut_key(key), "{section:?}");
            assert_eq!(Some(section), Section::from_shortcut_key(&key.to_lowercase()));
        }
        assert_eq!(None, Section::from_shortcut_key("k"));
        assert_eq!(None, Section::from_shortcut_key("h"));
    }
}
