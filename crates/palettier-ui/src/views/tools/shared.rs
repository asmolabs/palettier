//! What several tools share: picking the candidate tubes, the closest mix of a
//! target, and the link to the Mixer.

use crate::state::{AppServices, AppState, Section};
use crate::theme::ColorSwatch;
use dioxus::prelude::*;
use palettier_domain::color::Rgb;
use palettier_domain::mix::MixSuggestion;
use palettier_domain::paint::{Paint, PaintSystem};
use palettier_domain::palette::Palette;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex};

/// The palettes the mixes are computed from: those of the working system (and the empty
/// ones, which belong to no system yet).
pub(super) fn working_palettes(all: &[Palette], system: PaintSystem) -> Vec<Palette> {
    all.iter()
        .filter(|p| p.paints.is_empty() || p.system() == system)
        .cloned()
        .collect()
}

/// The tubes of the chosen palette; past the last palette, the in-stock tubes of the
/// working system (`system_paints`).
pub(super) fn active_candidates(palettes: &[Palette], idx: usize, system_paints: &[Paint]) -> Vec<Paint> {
    match palettes.get(idx) {
        Some(palette) => palette.paints.clone(),
        None => system_paints.iter().filter(|p| p.in_stock).cloned().collect(),
    }
}

/// Stable key of a catalog paint in a select: brand and name are unique together.
pub(super) fn paint_key(p: &Paint) -> String {
    format!("{}|{}", p.brand, p.name)
}

/// The paint whose key is `key`, or the first one when nothing (valid) is selected.
pub(super) fn pick(paints: &[Paint], key: Option<&str>) -> Option<Paint> {
    key.and_then(|k| paints.iter().find(|p| paint_key(p) == k))
        .or_else(|| paints.first())
        .cloned()
}

/// The colour of `hex`, or a grey of value `grey` when it does not parse.
pub(super) fn rgb_or_grey(hex: &str, grey: f64) -> Rgb {
    Rgb::of_hex(hex).unwrap_or_else(|_| Rgb::new(grey, grey, grey))
}

type MixCacheKey = ((u64, u64, u64), u64);

const MIX_CACHE_CAP: usize = 512;

#[derive(Default)]
struct MixCache {
    map: HashMap<MixCacheKey, Option<MixSuggestion>>,
    order: VecDeque<MixCacheKey>,
}

static MIX_CACHE: LazyLock<Mutex<MixCache>> = LazyLock::new(|| Mutex::new(MixCache::default()));

/// Stable fingerprint of a candidate pool, sensitive to tube edits and calibration changes.
pub(super) fn pool_fingerprint(candidates: &[Paint]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    candidates.len().hash(&mut h);
    for p in candidates {
        p.brand.hash(&mut h);
        p.name.hash(&mut h);
        p.hex_color.hash(&mut h);
        p.tint_hex.hash(&mut h);
        (p.opacity as u8).hash(&mut h);
        p.tinting_strength.to_bits().hash(&mut h);
        (p.system as u8).hash(&mut h);
    }
    h.finish()
}

fn cache_key(target: Rgb, pool_fp: u64) -> MixCacheKey {
    (
        (target.r().to_bits(), target.g().to_bits(), target.b().to_bits()),
        pool_fp,
    )
}

fn store_best_mix(key: MixCacheKey, value: Option<MixSuggestion>) {
    let Ok(mut guard) = MIX_CACHE.lock() else {
        return;
    };
    if !guard.map.contains_key(&key) {
        if guard.order.len() >= MIX_CACHE_CAP
            && let Some(oldest) = guard.order.pop_front()
        {
            guard.map.remove(&oldest);
        }
        guard.order.push_back(key);
    }
    guard.map.insert(key, value);
}

/// The closest mix of `target` from `candidates`, with at most three tubes, cached in memory.
pub(super) fn best_mix(_services: &AppServices, target: Rgb, candidates: &[Paint]) -> Option<MixSuggestion> {
    let key = cache_key(target, pool_fingerprint(candidates));
    if let Ok(guard) = MIX_CACHE.lock()
        && let Some(hit) = guard.map.get(&key)
    {
        return hit.clone();
    }
    let found = palettier_domain::mix::suggest_mixes(target, candidates, 1, Some(3))
        .into_iter()
        .next();
    store_best_mix(key, found.clone());
    found
}

/// Opens the Mixer on `hex`.
pub(super) fn open_in_mixer(mut state: AppState, hex: String) {
    state.mixer_target_hex.set(hex);
    state.section.set(Section::Mixer);
}

/// A choice in a list of colours (metal, effect, light source): its swatch, label and
/// hex; clicking it selects `value`.
pub(super) fn swatch_option<T: Copy + PartialEq + 'static>(
    mut selected: Signal<T>,
    value: T,
    hex: &str,
    label: &str,
) -> Element {
    let is_sel = *selected.read() == value;
    rsx! {
        div {
            class: if is_sel { "card-subtle active" } else { "card-subtle" },
            style: if is_sel { "border-color: var(--accent); cursor: pointer; padding: 10px;" } else { "cursor: pointer; padding: 10px;" },
            onclick: move |_| selected.set(value),
            div { class: "row u-gap-10 u-ai-center",
                ColorSwatch { hex: hex.to_string(), size: 28 }
                div {
                    div { class: "u-fw-700 u-fs-13", "{label}" }
                    div { class: "mono u-fs-11 u-op-0p7", "{hex}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint(brand: &str, name: &str, system: PaintSystem, in_stock: bool) -> Paint {
        let mut p = Paint::new(brand, name, "#808080").in_system(system);
        p.in_stock = in_stock;
        p
    }

    #[test]
    fn past_the_last_palette_the_in_stock_drawer_is_used() {
        let mut palette = Palette::new("Portrait");
        palette.paints = vec![paint("W&N", "Ivory Black", PaintSystem::Oil, false)];
        let drawer = vec![
            paint("W&N", "Titanium White", PaintSystem::Oil, true),
            paint("W&N", "Raw Umber", PaintSystem::Oil, false),
        ];
        let palettes = vec![palette];
        assert_eq!("Ivory Black", active_candidates(&palettes, 0, &drawer)[0].name);
        let fallback = active_candidates(&palettes, 1, &drawer);
        assert_eq!(1, fallback.len());
        assert_eq!("Titanium White", fallback[0].name);
    }

    #[test]
    fn pick_falls_back_to_the_first_paint() {
        let paints = vec![
            paint("W&N", "Ivory Black", PaintSystem::Oil, true),
            paint("W&N", "Raw Umber", PaintSystem::Oil, true),
        ];
        assert_eq!("Raw Umber", pick(&paints, Some("W&N|Raw Umber")).unwrap().name);
        assert_eq!("Ivory Black", pick(&paints, Some("nope")).unwrap().name);
        assert_eq!("Ivory Black", pick(&paints, None).unwrap().name);
        assert!(pick(&[], None).is_none());
    }
}
