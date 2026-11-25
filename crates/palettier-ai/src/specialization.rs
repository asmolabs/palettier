use crate::settings::{AiProvider, AiSettings};
use palettier_domain::error::{DomainError, DomainResult};
use palettier_domain::i18n::Locale;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

/// Domain-tuned local Ollama specializations for Palettier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AiSpecialization {
    /// Local vision & scheme planner trained via system instructions for unpainted miniatures.
    MiniatureScheme,
    /// Local colorist & pigment chemist for Kubelka-Munk paint mixtures.
    MixChemist,
}

impl AiSpecialization {
    pub const ALL: [Self; 2] = [Self::MiniatureScheme, Self::MixChemist];

    pub fn model_name(self) -> &'static str {
        match self {
            Self::MiniatureScheme => "palettier-fig",
            Self::MixChemist => "palettier-mix",
        }
    }

    pub fn title(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::MiniatureScheme, Locale::Fr) => "Spécialiste Figurine & Schémas (palettier-fig)",
            (Self::MiniatureScheme, Locale::En) => "Miniature & Scheme Specialist (palettier-fig)",
            (Self::MixChemist, Locale::Fr) => "Spécialiste Chimie & Mélanges (palettier-mix)",
            (Self::MixChemist, Locale::En) => "Pigment & Mix Chemist (palettier-mix)",
        }
    }

    pub fn summary(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::MiniatureScheme, Locale::Fr) => {
                "Lit une photo de figurine non peinte, repère les pièces sculptées (armure, cape, peau, métaux, socle), positionne leurs ancres (x,y) et propose un schéma cohérent."
            }
            (Self::MiniatureScheme, Locale::En) => {
                "Reads unpainted miniature photos, locates sculpted regions (armor, cloak, skin, metallics, base), places normalized (x,y) anchors, and proposes cohesive schemes."
            }
            (Self::MixChemist, Locale::Fr) => {
                "Analyse les mélanges Kubelka-Munk : opacité, pouvoir colorant, température des ombres/lumières, risques de boue ou d'aspect crayeux, et dilution acrylique/huile."
            }
            (Self::MixChemist, Locale::En) => {
                "Evaluates Kubelka-Munk mixes: opacity, tinting strength, warm/cool shadow & highlight pairs, mud/chalk risk, and acrylic vs oil dilution."
            }
        }
    }

    pub fn system_prompt(self) -> &'static str {
        match self {
            Self::MiniatureScheme => concat!(
                "You are palettier-fig, a master miniature painter and color director.\n",
                "Expertise:\n",
                "- Inspect unpainted grey, zenithal, or bare-plastic miniature photos alongside optional reference art and text prompts.\n",
                "- Identify distinct physical regions on the sculpt (e.g., helmet/head, armor plates, cloak/cloth, belt/leather, weapon/blade, metallic trim, skin, scenic base).\n",
                "- Provide exact normalized anchor coordinates anchorX and anchorY in [0.0, 1.0] (0=left/top, 1=right/bottom) pointing directly onto each part visible on the unpainted miniature.\n",
                "- Design readable miniature schemes (tabletop contrast, clear focal point near head/torso, warm/cool balance, desaturated base so the hero pops, avoid near-black silhouettes).\n",
                "- When a user paint palette is listed, bias colors toward achievable hues from those tubes.\n",
                "- Always respond strictly in valid JSON matching the requested schema."
            ),
            Self::MixChemist => concat!(
                "You are palettier-mix, an artist-grade pigment chemist and paint mixer for miniature & scale modeling.\n",
                "Expertise:\n",
                "- Evaluate mathematical Kubelka-Munk mixing ratios in practical brush/palette reality.\n",
                "- Account for pigment opacity (opaque earths/titanium vs transparent phthalos/quinacridones), extreme tinting power (e.g., Prussian/Phthalo blue dominating mixes), and binder behavior (Acrylic fast drying & satin shift vs Oil slow open time, fat-over-lean, solvent sensitivity).\n",
                "- Prevent common failures: titanium white chalkiness in reds/shadows, black killing saturation (recommend chromatic darks like Burnt Umber + Ultramarine instead).\n",
                "- Recommend exact shadow-shift and highlight-shift additions from the artist's available tubes.\n",
                "- Always respond strictly in valid JSON matching the requested schema."
            ),
        }
    }

    /// Generates an Ollama `Modelfile` specialized from `base_model` (e.g. `gemma4:e4b`).
    pub fn modelfile(self, base_model: &str) -> String {
        let base = if base_model.trim().is_empty() {
            AiProvider::Ollama.default_model()
        } else {
            base_model.trim()
        };
        format!(
            "FROM {base}\nPARAMETER temperature 0.2\nPARAMETER num_ctx 8192\nSYSTEM \"\"\"{}\"\"\"\n",
            self.system_prompt()
        )
    }

    /// Returns true if `model_id` (from Ollama `/api/tags`) matches this specialized model.
    pub fn matches_tag(self, model_id: &str) -> bool {
        let bare = model_id.split(':').next().unwrap_or(model_id);
        bare.eq_ignore_ascii_case(self.model_name())
    }
}

/// Checks installed models and builds specialized local models directly on Ollama (`POST /api/create`).
pub async fn create_specialized_in_ollama(
    settings: &AiSettings,
    spec: AiSpecialization,
    base_model: &str,
) -> DomainResult<String> {
    if settings.provider != AiProvider::Ollama {
        return Err(DomainError::InvalidArgument(
            "La création de modèles spécialisés nécessite le fournisseur Ollama (local).".to_string(),
        ));
    }
    let base_url = settings.validated_base_url()?;
    let base = if base_model.trim().is_empty() {
        AiProvider::Ollama.default_model()
    } else {
        base_model.trim()
    };
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| DomainError::Service(format!("Client HTTP impossible à créer: {e}")))?;

    let url = format!("{base_url}/api/create");
    let payload = json!({
        "model": spec.model_name(),
        "from": base,
        "system": spec.system_prompt(),
        "parameters": {
            "temperature": 0.2,
            "num_ctx": 8192
        },
        "stream": false
    });

    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| DomainError::Service(format!("Ollama injoignable ({url}): {e}")))?;
    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .map_err(|e| DomainError::Service(format!("Réponse Ollama /api/create illisible: {e}")))?;

    if !status.is_success() {
        let msg = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Erreur lors de la création du modèle");
        return Err(DomainError::Service(format!("Ollama ({status}): {msg}")));
    }
    Ok(spec.model_name().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modelfile_embeds_base_model_and_specialization_prompt() {
        let mf = AiSpecialization::MiniatureScheme.modelfile("gemma4:e4b");
        assert!(mf.contains("FROM gemma4:e4b"));
        assert!(mf.contains("palettier-fig"));
        assert!(mf.contains("anchorX"));

        let mix_mf = AiSpecialization::MixChemist.modelfile("");
        assert!(mix_mf.contains("FROM gemma4:e4b"));
        assert!(mix_mf.contains("palettier-mix"));
        assert!(mix_mf.contains("Kubelka-Munk"));
    }

    #[test]
    fn tag_matching_ignores_latest_suffix() {
        assert!(AiSpecialization::MiniatureScheme.matches_tag("palettier-fig:latest"));
        assert!(AiSpecialization::MixChemist.matches_tag("palettier-mix"));
        assert!(!AiSpecialization::MixChemist.matches_tag("gemma4:e4b"));
    }
}
