//! Error types and result definitions for the domain layer.
//!
//! The domain reports *what* went wrong as data ([`RuleViolation`](crate::error::RuleViolation), [`ValueKind`](crate::error::ValueKind)); turning an
//! error into a sentence for the user is the job of the `palettier-i18n` crate. The [`Display`]
//! implementations below are neutral, technical English meant for logs and developers.
//!
//! [`Display`]: std::fmt::Display

use thiserror::Error;

/// Domain error variants covering validation, calculation, parsing, and persistence issues.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum DomainError {
    /// The supplied hex string does not represent a valid RGB hex color.
    #[error("invalid hex color: {0}")]
    InvalidHex(String),

    /// A business rule of the domain was violated.
    #[error(transparent)]
    Rule(#[from] RuleViolation),

    /// An input parameter failed validation in an adapter (free-form, untranslated detail).
    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    /// A bilingual validation error raised by an adapter (UI, data, AI). The domain itself never
    /// builds this variant: it reports a [`RuleViolation`] instead.
    #[error("invalid argument: {en}")]
    LocalizedArgument {
        /// French validation message.
        fr: String,
        /// English validation message.
        en: String,
    },

    /// A parsing failure occurred while loading catalog or reference CSV data.
    #[error("CSV format error in {location}: {message}")]
    CsvError {
        /// File or record identifier where the error occurred.
        location: String,
        /// Detail of the parsing problem.
        message: String,
    },

    /// An external service or network operation failed (e.g. AI provider HTTP call).
    #[error("external service error: {0}")]
    Service(String),

    /// A storage or database persistence invariant was violated.
    #[error("persistence error: {0}")]
    Persistence(String),
}

impl DomainError {
    /// Constructs a bilingual validation error carrying French and English descriptions.
    ///
    /// Reserved for adapters; domain code returns a typed [`RuleViolation`].
    pub fn localized(fr: impl Into<String>, en: impl Into<String>) -> Self {
        Self::LocalizedArgument {
            fr: fr.into(),
            en: en.into(),
        }
    }

    /// Shorthand for an [`RuleViolation::UnknownValue`] parse error.
    pub fn unknown_value(kind: ValueKind, value: impl Into<String>) -> Self {
        Self::Rule(RuleViolation::UnknownValue {
            kind,
            value: value.into(),
        })
    }
}

/// A business rule enforced by the domain, with the offending values attached.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RuleViolation {
    /// Workshop temperature outside -20..=60 °C.
    #[error("temperature out of range (-20..60 °C): {celsius}")]
    TemperatureOutOfRange {
        /// Rejected temperature.
        celsius: f64,
    },
    /// Relative humidity outside 0..=100 %.
    #[error("humidity out of range (0..100 %): {percent}")]
    HumidityOutOfRange {
        /// Rejected humidity.
        percent: f64,
    },
    /// Medium proportion outside [0, 1].
    #[error("medium ratio out of range [0, 1]: {ratio}")]
    MediumRatioOutOfRange {
        /// Rejected ratio.
        ratio: f64,
    },
    /// A color average was requested on no sample.
    #[error("empty color sample")]
    EmptyColorSample,
    /// Colors and weights are empty or of different lengths.
    #[error("weights and colors must be non-empty and have the same length")]
    WeightsMismatch,
    /// Colorants and weights are empty or of different lengths.
    #[error("weights and colorants must be non-empty and have the same length")]
    ColorantWeightsMismatch,
    /// The weights of a mix sum to zero or less.
    #[error("total weight must be strictly positive")]
    NonPositiveTotalWeight,
    /// A pixel buffer does not match its declared dimensions.
    #[error("{pixels} pixels for {width}×{height}")]
    PixelCountMismatch {
        /// Number of pixels supplied.
        pixels: usize,
        /// Declared width.
        width: usize,
        /// Declared height.
        height: usize,
    },
    /// A paint dose is zero or negative.
    #[error("amount must be strictly positive")]
    NonPositiveAmount,
    /// A mix without any paint.
    #[error("a mix requires at least one paint")]
    EmptyMix,
    /// Oil and acrylic paints in the same mix.
    #[error("oil and acrylic paints cannot be mixed")]
    OilAcrylicMix,
    /// A painting plan was requested without any sampled color.
    #[error("no sampled point in any color group")]
    NoSampledPoints,
    /// A stored or typed code does not name any known value.
    #[error("unknown {kind:?}: {value}")]
    UnknownValue {
        /// Which enumeration was being parsed.
        kind: ValueKind,
        /// The rejected text.
        value: String,
    },
}

/// Enumerations parsed from text (database codes, CSV columns, CLI arguments).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// [`crate::project::LayerKind`].
    LayerKind,
    /// [`crate::project::PhotoRole`].
    PhotoRole,
    /// [`crate::paint::Medium`].
    Medium,
    /// [`crate::paint::Technique`].
    Technique,
    /// [`crate::paint::DryingClass`].
    DryingClass,
    /// [`crate::paint::Opacity`].
    Opacity,
    /// [`crate::paint::LayerThickness`].
    LayerThickness,
    /// [`crate::paint::Ventilation`].
    Ventilation,
    /// [`crate::paint::PaintSystem`].
    PaintSystem,
}

/// Specialized [`Result`] type for Palettier domain operations.
pub type DomainResult<T> = Result<T, DomainError>;
