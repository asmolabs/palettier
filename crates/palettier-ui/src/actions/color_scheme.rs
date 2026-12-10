//! Color scheme studio: from references and a description to named color zones, then to a
//! painted preview rendered by the configured image generator.

use palettier_i18n::ErrorText;
use crate::state::AppServices;
use palettier_ai::{GeneratedPreview, ImageGenRequest};
use palettier_domain::colorizer::{SchemeZone, propose_scheme};
use palettier_domain::error::{DomainError, DomainResult};
use palettier_domain::i18n::Locale;
use palettier_domain::image::PixelMap;
use palettier_domain::paint::Paint;

/// What the painter supplied for one proposal.
#[derive(Clone, Copy)]
pub struct SchemeInputs<'a> {
    /// The unpainted miniature photo.
    pub unpainted: &'a PixelMap,
    /// Reference images whose colors the scheme should follow.
    pub references: &'a [PixelMap],
    /// Free-text scheme description (« peau brune, cornes os… »).
    pub prompt: &'a str,
    /// Paints the zones are matched against.
    pub palette: &'a [Paint],
    /// Restrict zone colors to mixes achievable with `palette`.
    pub constrain: bool,
    pub locale: Locale,
}

/// Named zones ready to apply on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalysedScheme {
    pub zones: Vec<SchemeZone>,
    /// AI placement anchors `(zone id, x, y)`; empty means « segment automatically ».
    pub anchors: Vec<(u8, f64, f64)>,
    /// Title and notes from the AI analysis, when it answered.
    pub notes: Option<(String, String)>,
    /// Why the built-in analysis was used instead of the local AI, when it was.
    pub fallback_reason: Option<String>,
}

/// A proposal needs something to take colors from: references or a description.
pub fn check_proposal_inputs(references: &[PixelMap], prompt: &str) -> DomainResult<()> {
    if references.is_empty() && prompt.trim().is_empty() {
        return Err(DomainError::localized(
            "Ajoutez au moins une image de référence ou une description du schéma.",
            "Add at least one reference image or a scheme description.",
        ));
    }
    Ok(())
}

/// The built-in analysis: colors from the references' subject and from the description.
pub fn builtin_scheme(inputs: SchemeInputs<'_>, fallback_reason: Option<String>) -> AnalysedScheme {
    AnalysedScheme {
        zones: propose_scheme(
            inputs.references,
            inputs.prompt,
            inputs.palette,
            inputs.constrain,
            inputs.locale,
        ),
        anchors: Vec::new(),
        notes: None,
        fallback_reason,
    }
}

/// Analyses references and description into named zones with the local AI, falling back to
/// the built-in analysis when the AI is unavailable. Fails only when no usable color is found.
pub async fn analyse_scheme(
    services: &AppServices,
    inputs: SchemeInputs<'_>,
) -> DomainResult<AnalysedScheme> {
    check_proposal_inputs(inputs.references, inputs.prompt)?;
    let refs: Vec<&PixelMap> = inputs.references.iter().collect();
    let advised = services
        .scheme_advisor
        .advise(
            Some(inputs.unpainted),
            &refs,
            inputs.prompt,
            inputs.palette,
            inputs.constrain,
            inputs.locale,
        )
        .await;
    let scheme = match advised {
        Ok(proposed) if !proposed.zones.is_empty() => AnalysedScheme {
            zones: proposed.zones,
            anchors: proposed.anchors,
            notes: Some((proposed.title, proposed.general_notes)),
            fallback_reason: None,
        },
        Ok(_) => builtin_scheme(inputs, None),
        Err(e) => builtin_scheme(inputs, Some(e.message(inputs.locale))),
    };
    if scheme.zones.is_empty() {
        return Err(DomainError::localized(
            "Aucune couleur exploitable trouvée dans les références ou la description.",
            "No usable color found in the references or description.",
        ));
    }
    Ok(scheme)
}

/// Renders the painted preview. `scheme` drives the colors (empty: they are extracted from the
/// render); `progress` receives `(percent, stage)` updates while the generator runs.
pub async fn render_preview(
    services: &AppServices,
    inputs: SchemeInputs<'_>,
    scheme: &[SchemeZone],
    progress: Option<tokio::sync::watch::Sender<(Option<u8>, String)>>,
) -> DomainResult<GeneratedPreview> {
    let refs: Vec<&PixelMap> = inputs.references.iter().collect();
    services
        .image_gen_service
        .generate_with_progress(
            ImageGenRequest {
                unpainted: inputs.unpainted,
                references: &refs,
                prompt_text: inputs.prompt,
                scheme,
                palette: inputs.palette,
                constrain_palette: inputs.constrain,
                locale: inputs.locale,
            },
            progress,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use palettier_domain::colorizer::demo_unpainted_miniature;

    fn inputs<'a>(unpainted: &'a PixelMap, refs: &'a [PixelMap], prompt: &'a str) -> SchemeInputs<'a> {
        SchemeInputs {
            unpainted,
            references: refs,
            prompt,
            palette: &[],
            constrain: false,
            locale: Locale::Fr,
        }
    }

    #[test]
    fn a_proposal_needs_references_or_a_description() {
        assert!(check_proposal_inputs(&[], "   ").is_err());
        assert!(check_proposal_inputs(&[], "cape rouge").is_ok());
        assert!(check_proposal_inputs(&[demo_unpainted_miniature()], "").is_ok());
    }

    #[test]
    fn builtin_scheme_turns_the_description_into_named_zones() {
        let mini = demo_unpainted_miniature();
        let scheme = builtin_scheme(
            inputs(&mini, &[], "peau brune, cornes os, socle gris"),
            Some("Ollama off".to_string()),
        );
        let names: Vec<&str> = scheme.zones.iter().map(|z| z.name.as_str()).collect();
        assert!(names.contains(&"Peau"), "{names:?}");
        assert!(names.contains(&"Cornes"), "{names:?}");
        assert!(scheme.anchors.is_empty());
        assert_eq!(scheme.fallback_reason.as_deref(), Some("Ollama off"));
    }
}
