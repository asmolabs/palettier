//! The tools: every one opens from its section's tabs, in both systems.

use super::harness::Ui;
use crate::state::Section;
use crate::views::tools::Tool;
use palettier_domain::i18n::Locale;

async fn open_every_tool(ui: &mut Ui) -> usize {
    let mut opened = 0;
    for section in Section::ALL {
        let tools = Tool::of(section);
        if tools.len() < 2 {
            continue;
        }
        ui.click_in("sidebar", section.label(Locale::Fr)).await;
        for tool in tools {
            ui.click_in("tool-tabs", tool.tab_label(Locale::Fr)).await;
            assert_eq!(ui.peek(|s| s.active_tool(section)), Some(tool));
            if !tool.is_screen() {
                ui.assert_shows(tool.label(Locale::Fr)).await;
            }
            opened += 1;
        }
    }
    opened
}

#[tokio::test(flavor = "current_thread")]
async fn every_tool_opens_in_oil() {
    let mut ui = Ui::studio().await;
    assert_eq!(open_every_tool(&mut ui).await, Tool::ALL.len());
}

#[tokio::test(flavor = "current_thread")]
async fn every_tool_opens_in_acrylic() {
    let mut ui = Ui::studio().await;
    ui.click_in("system-segment", "Acrylique").await;
    assert_eq!(open_every_tool(&mut ui).await, Tool::ALL.len());
    ui.click_in("sidebar", "Séchage & médiums").await;
    ui.click_in("tool-tabs", "Boîte chauffante").await;
    ui.assert_shows("Outil propre à l'huile.").await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_section_remembers_its_open_tool() {
    let mut ui = Ui::studio().await;
    ui.click_in("sidebar", "Effets").await;
    ui.click_in("tool-tabs", "Lumière (OSL)").await;
    ui.click_in("sidebar", "Catalogue").await;
    ui.click_in("sidebar", "Effets").await;
    ui.assert_shows("Source de lumière (OSL)").await;
}

#[tokio::test(flavor = "current_thread")]
async fn switching_to_acrylic_keeps_a_valid_palette_when_oil_had_more_palettes() {
    let mut ui = Ui::studio().await;
    ui.click_in("sidebar", "Effets").await;
    // Choose the 3rd oil palette (index 2: Palette Zorn -> 4 tubes), then switch
    // to Acrylic (2 palettes): must clamp to a palette instead of falling back to all 1,427 pots.
    ui.type_into("Palette des mélanges", "2").await;
    ui.assert_shows("4 tubes").await;
    ui.click_in("system-segment", "Acrylique").await;
    ui.assert_hides("1427 tubes").await;
    ui.assert_shows("13 tubes").await;
}

#[tokio::test(flavor = "current_thread")]
async fn color_scheme_preview_runs_demo_proposes_and_creates_project() {
    let mut ui = Ui::studio().await;
    ui.click_in("sidebar", "Assistant IA").await;
    ui.click_in("tool-tabs", "Schéma sur figurine").await;
    ui.assert_shows("Charger figurine non peinte…").await;

    ui.click("Essayer figurine démo").await;
    ui.assert_shows("Avant (non peinte)").await;
    ui.assert_shows("Après (cliquable)").await;

    ui.type_into(
        "ex. Visage peau chaude, armure bleu impérial, cape rouge écarlate, or, cuir brun, socle gris",
        "armure bleu impérial, cape rouge, or, peau chaude",
    )
    .await;
    ui.click("🪄 Proposer & coloriser").await;
    ui.assert_shows("🧠 Analyser fig & schéma (IA locale)").await;
    ui.assert_shows("✨ Aperçu réaliste (Rust candle)").await;
    ui.assert_shows("Mélangeur →").await;

    ui.click("Curseur").await;
    ui.assert_shows("Après (50%)").await;

    ui.type_into("Nom du projet (ex. Capitaine Ultramarine)", "Chevalier Test")
        .await;
    ui.click("+ Créer le Projet avec cet aperçu").await;
    ui.assert_shows("Chevalier Test").await;
}

#[tokio::test(flavor = "current_thread")]
async fn mixer_and_settings_show_specialized_local_ai_controls() {
    let mut ui = Ui::studio().await;
    ui.click_in("sidebar", "Mélangeur").await;
    ui.assert_shows("Conseil chimie des pigments (IA locale)").await;
    ui.assert_shows("🧠 Analyser ce mélange").await;

    ui.click_in("sidebar", "Paramètres").await;
    ui.assert_shows("Modèles locaux spécialisés (Figs & Mixs)").await;
    ui.assert_shows("⚡ Spécialiser dans Ollama").await;
    ui.assert_shows("Rendu photoréaliste sur figurine (Rust candle / ComfyUI / Gemini)")
        .await;
    ui.assert_shows("Poids locaux GGUF / Safetensors").await;
}
