//! Painting in series: how much mother mix a squad needs.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MiniatureScale {
    Scale28mm,
    Scale32mm,
    Scale54mm,
    Scale75mm,
    Bust1_10,
}

impl MiniatureScale {
    pub const ALL: [MiniatureScale; 5] = [
        MiniatureScale::Scale28mm,
        MiniatureScale::Scale32mm,
        MiniatureScale::Scale54mm,
        MiniatureScale::Scale75mm,
        MiniatureScale::Bust1_10,
    ];

    pub fn label(&self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Scale28mm, Locale::Fr) => "28mm (Infanterie classique / Historique)",
            (Self::Scale28mm, Locale::En) => "28mm (Classic infantry / Historical)",
            (Self::Scale32mm, Locale::Fr) => "32mm Héroïque (Space Marines, Warhammer 40k)",
            (Self::Scale32mm, Locale::En) => "32mm Heroic (Space Marines, 40k)",
            (Self::Scale54mm, Locale::Fr) => "54mm (Grand format d'infanterie)",
            (Self::Scale54mm, Locale::En) => "54mm (Large infantry scale)",
            (Self::Scale75mm, Locale::Fr) => "75mm (Figurine d'exposition)",
            (Self::Scale75mm, Locale::En) => "75mm (Display figure)",
            (Self::Bust1_10, Locale::Fr) => "Buste 1/10 ou 1/12 (Grande surface)",
            (Self::Bust1_10, Locale::En) => "1/10 or 1/12 Bust (Large surface)",
        }
    }

    pub fn surface_multiplier(&self) -> f64 {
        match self {
            Self::Scale28mm => 1.0,
            Self::Scale32mm => 1.4,
            Self::Scale54mm => 3.2,
            Self::Scale75mm => 6.0,
            Self::Bust1_10 => 12.0,
        }
    }
}

pub struct BatchMotherMixRequirements {
    pub volume_ml: f64,
    pub matchstick_heads: u32,
    pub hazelnuts: f64,
    pub open_palette_hours: u32,
    pub airtight_pot_days: u32,
    pub freezer_days: u32,
    pub advice: String,
}

pub struct BatchMotherMixCalculator;

impl BatchMotherMixCalculator {
    pub fn calculate(
        scale: MiniatureScale,
        model_count: u32,
        is_full_coverage: bool,
        locale: Locale,
    ) -> BatchMotherMixRequirements {
        let count = model_count.clamp(1, 150) as f64;
        let base_ml_per_model = if is_full_coverage { 0.08 } else { 0.03 };
        let volume_ml = (base_ml_per_model * scale.surface_multiplier() * count).max(0.05);

        let matchstick_heads = (volume_ml / 0.02).ceil() as u32;
        let hazelnuts = (volume_ml / 0.3 * 10.0).round() / 10.0;

        let advice = match locale {
            Locale::Fr => format!(
                "Pour {} figurine(s) à l'échelle {} : préparez environ {} ml de mélange mère (~{} noisettes de pâte). Conservez dans un petit godet hermétique pour éviter l'oxydation entre vos sessions.",
                model_count, scale.label(locale), (volume_ml * 100.0).round() / 100.0, hazelnuts
            ),
            Locale::En => format!(
                "For {} model(s) at {} scale: prepare approx {} ml of mother mix (~{} hazelnut portions). Store in an airtight screw pot between painting sessions.",
                model_count, scale.label(locale), (volume_ml * 100.0).round() / 100.0, hazelnuts
            ),
        };

        BatchMotherMixRequirements {
            volume_ml,
            matchstick_heads,
            hazelnuts,
            open_palette_hours: 12,
            airtight_pot_days: 7,
            freezer_days: 30,
            advice,
        }
    }
}
