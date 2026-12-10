//! User-facing wording for Palettier.
//!
//! The domain reports errors as typed data ([`DomainError`], [`RuleViolation`]); this crate turns
//! them into French or English sentences. Adapters (UI, data import, CLI) import [`ErrorText`]
//! and call `.message(locale)`.
//!
//! ```
//! use palettier_domain::error::{DomainError, RuleViolation};
//! use palettier_domain::i18n::Locale;
//! use palettier_i18n::ErrorText;
//!
//! let err = DomainError::from(RuleViolation::HumidityOutOfRange { percent: 120.0 });
//! assert_eq!(err.message(Locale::En), "Invalid argument: humidity out of range (0..100 %): 120");
//! assert_eq!(err.message(Locale::Fr), "Argument invalide : humidité hors plage (0..100 %) : 120");
//! ```

use palettier_domain::error::{DomainError, RuleViolation, ValueKind};
use palettier_domain::i18n::Locale;

/// Localized rendering of an error for the end user.
pub trait ErrorText {
    /// The error as a full sentence in `locale`.
    fn message(&self, locale: Locale) -> String;
}

impl ErrorText for DomainError {
    fn message(&self, locale: Locale) -> String {
        let fr = locale == Locale::Fr;
        match self {
            Self::InvalidHex(hex) if fr => format!("Code hexadécimal invalide : {hex}"),
            Self::InvalidHex(hex) => format!("Invalid hexadecimal code: {hex}"),
            Self::Rule(rule) if fr => format!("Argument invalide : {}", rule.message(locale)),
            Self::Rule(rule) => format!("Invalid argument: {}", rule.message(locale)),
            Self::InvalidArgument(msg) if fr => format!("Argument invalide : {msg}"),
            Self::InvalidArgument(msg) => format!("Invalid argument: {msg}"),
            Self::LocalizedArgument { fr: text, .. } if fr => format!("Argument invalide : {text}"),
            Self::LocalizedArgument { en, .. } => format!("Invalid argument: {en}"),
            Self::CsvError { location, message } if fr => {
                format!("Erreur de format CSV dans {location} : {message}")
            }
            Self::CsvError { location, message } => {
                format!("CSV format error in {location}: {message}")
            }
            Self::Service(msg) if fr => format!("Erreur de service externe : {msg}"),
            Self::Service(msg) => format!("External service error: {msg}"),
            Self::Persistence(msg) if fr => format!("Erreur de persistance : {msg}"),
            Self::Persistence(msg) => format!("Persistence error: {msg}"),
        }
    }
}

impl ErrorText for RuleViolation {
    fn message(&self, locale: Locale) -> String {
        use RuleViolation as R;
        let tr = |fr: &str, en: &str| locale.tr(fr, en).to_string();
        match self {
            R::TemperatureOutOfRange { celsius } => match locale {
                Locale::Fr => format!("température hors plage (-20..60 °C) : {celsius}"),
                Locale::En => format!("temperature out of range (-20..60 °C): {celsius}"),
            },
            R::HumidityOutOfRange { percent } => match locale {
                Locale::Fr => format!("humidité hors plage (0..100 %) : {percent}"),
                Locale::En => format!("humidity out of range (0..100 %): {percent}"),
            },
            R::MediumRatioOutOfRange { ratio } => match locale {
                Locale::Fr => format!("proportion de médium hors de [0, 1] : {ratio}"),
                Locale::En => format!("medium ratio out of range [0, 1]: {ratio}"),
            },
            R::EmptyColorSample => tr("échantillon vide", "empty color sample"),
            R::WeightsMismatch => tr(
                "il faut autant de poids que de couleurs, et au moins une couleur",
                "weights and colors must be non-empty and have the same length",
            ),
            R::ColorantWeightsMismatch => tr(
                "il faut autant de poids que de colorants, et au moins un colorant",
                "weights and colorants must be non-empty and have the same length",
            ),
            R::NonPositiveTotalWeight => tr(
                "la somme des poids doit être strictement positive",
                "total weight must be strictly positive",
            ),
            R::PixelCountMismatch {
                pixels,
                width,
                height,
            } => match locale {
                Locale::Fr => format!("{pixels} pixels pour {width}×{height}"),
                Locale::En => format!("{pixels} pixels for {width}×{height}"),
            },
            R::NonPositiveAmount => tr(
                "la dose doit être strictement positive",
                "amount must be strictly positive",
            ),
            R::EmptyMix => tr(
                "un mélange demande au moins une peinture",
                "a mix requires at least one paint",
            ),
            R::OilAcrylicMix => tr(
                "on ne mélange pas huile et acrylique : l'une se dilue au solvant, l'autre à l'eau.",
                "do not mix oils and acrylics: one thins with solvent, the other with water.",
            ),
            R::NoSampledPoints => tr(
                "aucun point relevé : ajoutez au moins une couleur à un groupe.",
                "no sampled point: add at least one colour to a group.",
            ),
            R::UnknownValue { kind, value } => match locale {
                Locale::Fr => format!("{} inconnu(e) : {value}", kind_name(*kind, locale)),
                Locale::En => format!("unknown {}: {value}", kind_name(*kind, locale)),
            },
        }
    }
}

fn kind_name(kind: ValueKind, locale: Locale) -> &'static str {
    use ValueKind as K;
    match kind {
        K::LayerKind => locale.tr("type de couche", "layer kind"),
        K::PhotoRole => locale.tr("rôle de photo", "photo role"),
        K::Medium => locale.tr("médium", "medium"),
        K::Technique => locale.tr("technique", "technique"),
        K::DryingClass => locale.tr("classe de séchage", "drying class"),
        K::Opacity => locale.tr("opacité", "opacity"),
        K::LayerThickness => locale.tr("épaisseur de couche", "layer thickness"),
        K::Ventilation => locale.tr("ventilation", "ventilation"),
        K::PaintSystem => locale.tr("système de peinture", "paint system"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_reads_differently_in_each_language() {
        let errors = [
            DomainError::InvalidHex("ZZZ".into()),
            RuleViolation::OilAcrylicMix.into(),
            DomainError::unknown_value(ValueKind::Opacity, "FOO"),
            DomainError::Service("timeout".into()),
        ];
        for err in errors {
            assert_ne!(err.message(Locale::Fr), err.message(Locale::En), "{err:?}");
        }
    }

    #[test]
    fn unknown_values_name_the_enumeration() {
        let err = DomainError::unknown_value(ValueKind::PaintSystem, "GOUACHE");
        assert_eq!(
            err.message(Locale::En),
            "Invalid argument: unknown paint system: GOUACHE"
        );
        assert_eq!(
            err.message(Locale::Fr),
            "Argument invalide : système de peinture inconnu(e) : GOUACHE"
        );
    }

    #[test]
    fn adapter_messages_pass_through() {
        let err = DomainError::localized("trop court", "too short");
        assert_eq!(err.message(Locale::Fr), "Argument invalide : trop court");
        assert_eq!(err.message(Locale::En), "Invalid argument: too short");
    }
}
