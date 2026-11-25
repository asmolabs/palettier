use crate::engine::{ChatEngine, ImageAttachment};
use crate::schema::parse_json_object;
use crate::specialization::AiSpecialization;
use palettier_domain::color::Rgb;
use palettier_domain::colorizer::{SchemeZone, extract_reference_colors};
use palettier_domain::error::{DomainError, DomainResult};
use palettier_domain::i18n::Locale;
use palettier_domain::image::PixelMap;
use palettier_domain::mix;
use palettier_domain::paint::Paint;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemeZoneAdvice {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub target_hex: String,
    #[serde(default)]
    pub anchor_x: f64,
    #[serde(default)]
    pub anchor_y: f64,
    #[serde(default)]
    pub finish: String,
    #[serde(default)]
    pub rationale: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemeAdvice {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub general_notes: String,
    #[serde(default)]
    pub zones: Vec<SchemeZoneAdvice>,
}

/// Anchored scheme ready to apply directly onto a `ColorizerCanvas`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProposedAiScheme {
    pub title: String,
    pub general_notes: String,
    pub zones: Vec<SchemeZone>,
    pub anchors: Vec<(u8, f64, f64)>,
}

pub static SCHEME_ADVICE_SCHEMA: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string" },
            "generalNotes": { "type": "string" },
            "zones": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "targetHex": { "type": "string", "pattern": "^#[0-9A-Fa-f]{6}$" },
                        "anchorX": { "type": "number" },
                        "anchorY": { "type": "number" },
                        "finish": { "type": "string" },
                        "rationale": { "type": "string" }
                    },
                    "required": ["name", "targetHex", "anchorX", "anchorY", "finish", "rationale"]
                }
            }
        },
        "required": ["title", "generalNotes", "zones"]
    })
});

/// Multimodal local-AI advisor specialized in miniature sculpt reading & color schemes (`palettier-fig`).
pub struct SchemeAdvisorService {
    engine: Arc<dyn ChatEngine>,
}

impl SchemeAdvisorService {
    pub fn new(engine: Arc<dyn ChatEngine>) -> Self {
        Self { engine }
    }

    pub async fn advise(
        &self,
        unpainted: Option<&PixelMap>,
        references: &[&PixelMap],
        prompt_text: &str,
        palette: &[Paint],
        constrain_palette: bool,
        locale: Locale,
    ) -> DomainResult<ProposedAiScheme> {
        if unpainted.is_none() && references.is_empty() && prompt_text.trim().is_empty() {
            return Err(DomainError::InvalidArgument(
                locale
                    .tr(
                        "Fournissez une photo de figurine, une référence ou une description.",
                        "Provide a miniature photo, reference image, or scheme description.",
                    )
                    .to_string(),
            ));
        }

        let mut attachments = Vec::new();
        if let Some(mini) = unpainted {
            let png = palettier_image::encode_png(mini)?;
            attachments.push(ImageAttachment::new(png, "image/png"));
        }
        let ref_maps: Vec<PixelMap> = references.iter().take(3).map(|&m| m.clone()).collect();
        for ref_map in &ref_maps {
            let png = palettier_image::encode_png(ref_map)?;
            attachments.push(ImageAttachment::new(png, "image/png"));
        }
        let ref_swatches = if ref_maps.is_empty() {
            Vec::new()
        } else {
            extract_reference_colors(&ref_maps, 6)
        };

        let user_prompt = build_prompt(
            unpainted.is_some(),
            ref_maps.len(),
            &ref_swatches,
            prompt_text,
            palette,
            locale,
        );
        let raw = self
            .engine
            .complete_specialized(
                AiSpecialization::MiniatureScheme.model_name(),
                AiSpecialization::MiniatureScheme.system_prompt(),
                &user_prompt,
                &attachments,
                Some(&SCHEME_ADVICE_SCHEMA),
            )
            .await?;

        let advice: SchemeAdvice = parse_json_object(&raw, locale)?;
        Ok(to_colorizer_scheme(advice, palette, constrain_palette, locale))
    }
}

fn build_prompt(
    has_unpainted: bool,
    ref_count: usize,
    ref_swatches: &[Rgb],
    prompt_text: &str,
    palette: &[Paint],
    locale: Locale,
) -> String {
    let mut out = String::new();
    let hex_list = ref_swatches
        .iter()
        .map(Rgb::to_hex)
        .collect::<Vec<_>>()
        .join(", ");

    match locale {
        Locale::Fr => {
            if has_unpainted {
                out.push_str("Image 1 : PHOTO DE LA FIGURINE NON PEINTE à coloriser (place toutes les ancres anchorX, anchorY strictement sur les pièces visibles de cette Image 1, en ignorant le décor/table autour).\n");
            }
            if ref_count > 0 {
                let first_ref = if has_unpainted { 2 } else { 1 };
                out.push_str(&format!(
                    "Image(s) #{first_ref}.. : IMAGE(S) DE RÉFÉRENCE ({ref_count}) — SOURCE PRIORITAIRE DES COULEURS ET DE L'AMBIANCE.\n"
                ));
                out.push_str(
                    "RÈGLE IMPÉRATIVE : transpose fidèlement le schéma chromatique, les teintes dominantes, les accents et l'atmosphère des images de référence sur les parties équivalentes de la figurine (Image 1). Ne propose PAS de bleu/rouge générique si les références montrent autre chose.\n",
                );
                if !hex_list.is_empty() {
                    out.push_str(&format!(
                        "Couleurs dominantes extraites des références : {hex_list}\n"
                    ));
                }
            }
            if !prompt_text.trim().is_empty() {
                out.push_str(&format!("Consignes complémentaires du peintre : {}\n", prompt_text.trim()));
            }
            out.push_str(
                "\nPropose entre 4 et 7 zones distinctes adaptées à la sculpture de l'Image 1. Pour chaque zone, donne un nom français précis, la couleur cible #RRGGBB fidèle à la référence/demande, des coordonnées normalisées anchorX et anchorY (0..1) centrées au milieu de la pièce concernée sur l'Image 1, le fini conseillé, et comment la couleur vient de la référence.\n",
            );
        }
        Locale::En => {
            if has_unpainted {
                out.push_str("Image 1: UNPAINTED MINIATURE PHOTO to colorize (place every anchorX, anchorY strictly inside sculpted parts of Image 1, ignoring surrounding table/backdrop).\n");
            }
            if ref_count > 0 {
                let first_ref = if has_unpainted { 2 } else { 1 };
                out.push_str(&format!(
                    "Image(s) #{first_ref}..: REFERENCE IMAGE(S) ({ref_count}) — PRIMARY SOURCE OF COLORS & MOOD.\n"
                ));
                out.push_str(
                    "STRICT RULE: faithfully transfer the palette, dominant hues, accents, and finish mood of the reference image(s) onto the matching parts of Image 1. Do NOT default to generic blue/gold unless present in the references.\n",
                );
                if !hex_list.is_empty() {
                    out.push_str(&format!(
                        "Dominant swatches extracted from reference image(s): {hex_list}\n"
                    ));
                }
            }
            if !prompt_text.trim().is_empty() {
                out.push_str(&format!("Additional painter instructions: {}\n", prompt_text.trim()));
            }
            out.push_str(
                "\nPropose 4 to 7 distinct regions fitted to the sculpt in Image 1. Supply precise name, targetHex (#RRGGBB) faithful to the reference/prompt, normalized coordinates anchorX and anchorY (0..1) centered inside that sculpted piece on Image 1, finish note, and rationale citing the reference.\n",
            );
        }
    }

    if !palette.is_empty() {
        let note = if ref_count > 0 {
            locale.tr(
                "\nTubes disponibles dans la palette active (pour information, privilégie d'abord la fidélité aux images de référence) :\n",
                "\nAvailable active palette tubes (for context; prioritize faithfulness to reference images first):\n",
            )
        } else {
            locale.tr(
                "\nTubes disponibles dans la palette active :\n",
                "\nAvailable tubes in the active palette:\n",
            )
        };
        out.push_str(note);
        for p in palette.iter().take(28) {
            out.push_str(&format!("- {} ({}) {}\n", p.name, p.brand, p.hex_color));
        }
    }
    out
}

fn to_colorizer_scheme(
    advice: SchemeAdvice,
    palette: &[Paint],
    constrain_palette: bool,
    locale: Locale,
) -> ProposedAiScheme {
    let mut zones = Vec::new();
    let mut anchors = Vec::new();
    let source_tag = locale.tr("IA locale (palettier-fig)", "Local AI (palettier-fig)");

    for (idx, z) in advice.zones.into_iter().take(8).enumerate() {
        let Some(id) = u8::try_from(idx + 1).ok() else {
            break;
        };
        let target = Rgb::of_hex(&z.target_hex).unwrap_or(Rgb::new(112.0, 128.0, 144.0));
        let suggestion = if !palette.is_empty() {
            mix::suggest_mixes(target, palette, 1, Some(3))
                .into_iter()
                .next()
        } else {
            None
        };
        let (final_hex, mix_out) = if constrain_palette {
            if let Some(ref sug) = suggestion {
                (sug.color.to_hex(), Some(sug.clone()))
            } else {
                (target.to_hex(), suggestion)
            }
        } else {
            (target.to_hex(), suggestion)
        };

        let name = if z.name.trim().is_empty() {
            format!("{} {id}", locale.tr("Zone", "Zone"))
        } else {
            z.name.trim().to_string()
        };
        let source = if z.finish.trim().is_empty() {
            source_tag.to_string()
        } else {
            format!("{source_tag} · {}", z.finish.trim())
        };

        zones.push(SchemeZone {
            id,
            name,
            raw_hex: target.to_hex(),
            color_hex: final_hex,
            mix: mix_out,
            source,
        });
        anchors.push((
            id,
            if z.anchor_x.is_finite() {
                z.anchor_x.clamp(0.05, 0.95)
            } else {
                0.5
            },
            if z.anchor_y.is_finite() {
                z.anchor_y.clamp(0.05, 0.95)
            } else {
                ((idx as f64) + 0.5) / 6.0
            },
        ));
    }

    ProposedAiScheme {
        title: advice.title,
        general_notes: advice.general_notes,
        zones,
        anchors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use palettier_domain::colorizer::demo_unpainted_miniature;
    use palettier_domain::paint::PaintSystem;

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
    async fn scheme_advisor_parses_zones_anchors_and_palette_mixes() {
        let json = r##"{
            "title": "Chevalier Crépuscule",
            "generalNotes": "Contraste chaud/froid autour du heaume.",
            "zones": [
                {
                    "name": "Armure cobalt",
                    "targetHex": "#204080",
                    "anchorX": 0.5,
                    "anchorY": 0.42,
                    "finish": "Satiné",
                    "rationale": "Point focal"
                },
                {
                    "name": "Socle terre",
                    "targetHex": "#6B4E37",
                    "anchorX": 0.5,
                    "anchorY": 0.9,
                    "finish": "Mat",
                    "rationale": "Ancre la figurine"
                }
            ]
        }"##;
        let svc = SchemeAdvisorService::new(Arc::new(StubEngine(json.to_string())));
        let mini = demo_unpainted_miniature();
        let paint = Paint::new("Studio", "Ultramarine", "#214284").in_system(PaintSystem::Acrylic);

        let proposed = svc
            .advise(
                Some(&mini),
                &[],
                "Armure bleue et socle brun",
                &[paint],
                true,
                Locale::Fr,
            )
            .await
            .expect("advice");

        assert_eq!(proposed.title, "Chevalier Crépuscule");
        assert_eq!(proposed.zones.len(), 2);
        assert_eq!(proposed.anchors.len(), 2);
        assert_eq!(proposed.zones[0].color_hex, "#214284");
        assert!((proposed.anchors[0].2 - 0.42).abs() < 1e-6);
    }
}
