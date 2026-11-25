use crate::engine::ChatEngine;
use crate::schema::parse_json_object;
use crate::specialization::AiSpecialization;
use palettier_domain::color::Rgb;
use palettier_domain::error::{DomainError, DomainResult};
use palettier_domain::i18n::Locale;
use palettier_domain::mix::{MixSuggestion, PaintPart};
use palettier_domain::paint::{Paint, PaintSystem};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixAdvice {
    #[serde(default)]
    pub recommended_index: usize,
    #[serde(default)]
    pub verdict: String,
    #[serde(default)]
    pub pigment_chemistry: String,
    #[serde(default)]
    pub shadow_recipe: String,
    #[serde(default)]
    pub highlight_recipe: String,
    #[serde(default)]
    pub consistency_tip: String,
}

pub static MIX_ADVICE_SCHEMA: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "type": "object",
        "properties": {
            "recommendedIndex": { "type": "integer" },
            "verdict": { "type": "string" },
            "pigmentChemistry": { "type": "string" },
            "shadowRecipe": { "type": "string" },
            "highlightRecipe": { "type": "string" },
            "consistencyTip": { "type": "string" }
        },
        "required": [
            "recommendedIndex",
            "verdict",
            "pigmentChemistry",
            "shadowRecipe",
            "highlightRecipe",
            "consistencyTip"
        ]
    })
});

/// Specialized pigment-chemistry and mixing advisor (`palettier-mix`).
pub struct MixAdvisorService {
    engine: Arc<dyn ChatEngine>,
}

impl MixAdvisorService {
    pub fn new(engine: Arc<dyn ChatEngine>) -> Self {
        Self { engine }
    }

    pub async fn advise(
        &self,
        target: Rgb,
        system: PaintSystem,
        suggestions: &[MixSuggestion],
        bench_parts: &[PaintPart],
        palette: &[Paint],
        locale: Locale,
    ) -> DomainResult<MixAdvice> {
        if suggestions.is_empty() && bench_parts.is_empty() {
            return Err(DomainError::InvalidArgument(
                locale
                    .tr(
                        "Aucune recette ou tube sur le banc à analyser.",
                        "No suggested recipe or bench mixture to analyze.",
                    )
                    .to_string(),
            ));
        }

        let user_prompt = build_mix_prompt(target, system, suggestions, bench_parts, palette, locale);
        let raw = self
            .engine
            .complete_specialized(
                AiSpecialization::MixChemist.model_name(),
                AiSpecialization::MixChemist.system_prompt(),
                &user_prompt,
                &[],
                Some(&MIX_ADVICE_SCHEMA),
            )
            .await?;

        parse_json_object(&raw, locale)
    }
}

fn build_mix_prompt(
    target: Rgb,
    system: PaintSystem,
    suggestions: &[MixSuggestion],
    bench_parts: &[PaintPart],
    palette: &[Paint],
    locale: Locale,
) -> String {
    let sys_label = match (system, locale) {
        (PaintSystem::Oil, Locale::Fr) => "Huile (séchage lent, gras sur maigre, lavis essence)",
        (PaintSystem::Oil, Locale::En) => "Oil paint (slow open time, fat-over-lean, mineral spirit washes)",
        (PaintSystem::Acrylic, Locale::Fr) => "Acrylique figurine (séchage rapide, couche de base / glacis / eau)",
        (PaintSystem::Acrylic, Locale::En) => "Miniature acrylic (fast dry, basecoat / glaze / water dilution)",
    };

    let mut out = format!(
        "Target color: {}\nPaint system: {}\n\n",
        target.to_hex(),
        sys_label
    );

    if !suggestions.is_empty() {
        out.push_str("Kubelka-Munk candidates:\n");
        for (i, s) in suggestions.iter().take(5).enumerate() {
            let recipe = s
                .parts
                .iter()
                .map(|p| format!("{:.1}x {}", p.parts, p.paint.name))
                .collect::<Vec<_>>()
                .join(" + ");
            let pigs = s
                .parts
                .iter()
                .flat_map(|p| p.paint.pigments.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "[#{i}] achieved={} ΔE={:.1} recipe={} pigments=[{}]\n",
                s.color.to_hex(),
                s.delta_e,
                recipe,
                pigs
            ));
        }
        out.push('\n');
    }

    if !bench_parts.is_empty() {
        out.push_str("Current bench mixture:\n");
        for part in bench_parts {
            out.push_str(&format!(
                "- {:.1} parts {} ({}) {}\n",
                part.parts, part.paint.name, part.paint.brand, part.paint.hex_color
            ));
        }
        out.push('\n');
    }

    if !palette.is_empty() {
        out.push_str("Available tubes for shading/highlighting advice:\n");
        for p in palette.iter().take(24) {
            let pigs: Vec<&str> = p.pigments.iter().map(String::as_str).collect();
            out.push_str(&format!(
                "- {} ({}) {} opacity={} pigments=[{}]\n",
                p.name,
                p.brand,
                p.hex_color,
                p.opacity.as_db_str(),
                pigs.join(", ")
            ));
        }
    }

    match locale {
        Locale::Fr => out.push_str(
            "\nRéponds en français concis et pratique : recommande l'indice de la meilleure recette (recommendedIndex), explique le comportement pigmentaire (pigmentChemistry), propose un ajout pour ombrer sans salir (shadowRecipe), un ajout pour éclaircir sans rendre crayeux (highlightRecipe), et un conseil de dilution/application (consistencyTip).",
        ),
        Locale::En => out.push_str(
            "\nAnswer concisely and practically in English: pick recommendedIndex, explain pigmentChemistry (tinting strength & opacity), recommend shadowRecipe without mud, highlightRecipe without chalkiness, and consistencyTip for this binder.",
        ),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use crate::engine::ImageAttachment;
    use palettier_domain::mix::suggest_mixes;

    struct StubEngine(String);

    #[async_trait]
    impl ChatEngine for StubEngine {
        async fn complete(
            &self,
            _system: &str,
            _user: &str,
            _images: &[ImageAttachment],
            _schema: Option<&Value>,
        ) -> DomainResult<String> {
            Ok(self.0.clone())
        }
    }

    #[tokio::test]
    async fn mix_advisor_returns_structured_pigment_guidance() {
        let json = r#"{
            "recommendedIndex": 0,
            "verdict": "Mélange propre et saturé.",
            "pigmentChemistry": "PB29 domine vite ; doser le rouge d'abord.",
            "shadowRecipe": "Ajouter 1 pointe de Terre d'Ombre Brûlée.",
            "highlightRecipe": "Éclaircir au Jaune de Naples plutôt qu'au Blanc Titane pur.",
            "consistencyTip": "Dilution 1:1 à l'eau déminéralisée en 2 fines couches."
        }"#;
        let palette = vec![
            Paint::new("Studio", "Ultramarine", "#2233AA").in_system(PaintSystem::Acrylic),
            Paint::new("Studio", "Crimson", "#AA2233").in_system(PaintSystem::Acrylic),
        ];
        let target = Rgb::new(100.0, 40.0, 120.0);
        let sugs = suggest_mixes(target, &palette, 2, None);
        let svc = MixAdvisorService::new(Arc::new(StubEngine(json.to_string())));

        let advice = svc
            .advise(target, PaintSystem::Acrylic, &sugs, &[], &palette, Locale::Fr)
            .await
            .expect("advice");
        assert_eq!(advice.recommended_index, 0);
        assert!(advice.shadow_recipe.contains("Ombre"));
    }
}
