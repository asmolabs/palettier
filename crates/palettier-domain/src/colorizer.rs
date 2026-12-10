//! Local digital colorization over unpainted / undercoated miniature photos.
//!
//! Combines automatic foreground separation, spatial-value clustering, smart sculpt-aware flood
//! fill, and physically-inspired 3-stop glaze compositing with Kubelka-Munk palette matching.

use crate::color::{Rgb, delta_e_2000, linear_to_srgb, srgb_to_linear};
use crate::i18n::Locale;
use crate::image::{ImagePalette, PixelMap};
use crate::mix::{MixSuggestion, suggest_mixes};
use crate::paint::Paint;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

/// Preset color schemes tailored for miniature painting subjects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemePreset {
    ImperialGuard,
    ZornClassic,
    GrimdarkOlive,
    KnightSteelGold,
    ForestIvory,
}

impl SchemePreset {
    pub const ALL: [Self; 5] = [
        Self::ImperialGuard,
        Self::ZornClassic,
        Self::GrimdarkOlive,
        Self::KnightSteelGold,
        Self::ForestIvory,
    ];

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::ImperialGuard => locale.tr("Garde Impériale (Bleu / Rouge / Or)", "Imperial Guard (Blue / Red / Gold)"),
            Self::ZornClassic => locale.tr("Palette Zorn (Peau / Drap / Os)", "Zorn Palette (Skin / Cloth / Bone)"),
            Self::GrimdarkOlive => locale.tr("Grimdark (Olive / Rouille / Cuir)", "Grimdark (Olive / Rust / Leather)"),
            Self::KnightSteelGold => locale.tr("Chevalier (Acier / Or / Tabard)", "Knight (Steel / Gold / Tabard)"),
            Self::ForestIvory => locale.tr("Elfe & Forêt (Émeraude / Cuir / Ivoire)", "Forest Elf (Emerald / Leather / Ivory)"),
        }
    }

    /// Suggested prompt string describing this preset's zones and colors.
    pub fn sample_prompt(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::ImperialGuard, Locale::Fr) => {
                "Visage peau chaude, armure bleu impérial, cape rouge écarlate, ornements or, cuir brun, socle gris pierre"
            }
            (Self::ImperialGuard, Locale::En) => {
                "Face warm skin, imperial blue armor, scarlet red cloak, gold trim, brown leather, stone grey base"
            }
            (Self::ZornClassic, Locale::Fr) => {
                "Visage peau chaude, tunique cramoisi foncé, parchemin ivoire, bottes cuir noir, socle terre d'ombre"
            }
            (Self::ZornClassic, Locale::En) => {
                "Face warm skin, deep crimson tunic, ivory parchment, black leather boots, umber base"
            }
            (Self::GrimdarkOlive, Locale::Fr) => {
                "Casque olive sombre, blindage vert terne, traces rouille orange, sacoches cuir brun, lame acier, socle boue sombre"
            }
            (Self::GrimdarkOlive, Locale::En) => {
                "Dark olive helmet, drab green armor, rust orange weathering, brown leather pouches, steel blade, dark mud base"
            }
            (Self::KnightSteelGold, Locale::Fr) => {
                "Visière acier clair, plastron acier bleuté, bordures or chaud, tabard rouge foncé, gants cuir, socle pierre"
            }
            (Self::KnightSteelGold, Locale::En) => {
                "Light steel visor, blue-steel breastplate, warm gold trim, dark red tabard, leather gloves, stone base"
            }
            (Self::ForestIvory, Locale::Fr) => {
                "Visage peau pâle, cape vert émeraude, tunique ivoire, arc bois chaud, carquois cuir, socle mousse verte"
            }
            (Self::ForestIvory, Locale::En) => {
                "Pale skin face, emerald green cloak, ivory tunic, warm wood bow, leather quiver, moss green base"
            }
        }
    }
}

/// Interactive tool mode on the miniature colorizer canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrushMode {
    #[default]
    Fill,
    Brush,
    Erase,
}

/// One colored zone in the miniature scheme alongside its optional Kubelka-Munk palette match.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemeZone {
    pub id: u8,
    pub name: String,
    pub raw_hex: String,
    pub color_hex: String,
    pub source: String,
    pub mix: Option<MixSuggestion>,
}

impl SchemeZone {
    /// Returns the active display [`Rgb`] color used for rendering on the miniature.
    pub fn display_rgb(&self) -> Rgb {
        Rgb::of_hex(&self.color_hex).unwrap_or_else(|_| Rgb::new(0.5, 0.5, 0.5))
    }

    /// Recomputes `color_hex` and `mix` from `raw_hex`, active `candidates`, and constraint toggle.
    pub fn resolve_with_palette(&mut self, candidates: &[Paint], constrain: bool) {
        let raw = Rgb::of_hex(&self.raw_hex).unwrap_or_else(|_| Rgb::new(0.5, 0.5, 0.5));
        let mix = if candidates.is_empty() {
            None
        } else {
            suggest_mixes(raw, candidates, 1, Some(3)).into_iter().next()
        };
        let shown = if constrain {
            mix.as_ref().map(|m| m.color).unwrap_or(raw)
        } else {
            raw
        };
        self.color_hex = shown.to_hex();
        self.mix = mix;
    }
}

/// Prepared miniature shading canvas with foreground mask and editable zone indices.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorizerCanvas {
    pub width: usize,
    pub height: usize,
    pub original_argb: Vec<u32>,
    /// Contrast-normalized shading value in `[0.04, 0.96]`.
    pub shade: Vec<f64>,
    pub is_foreground: Vec<bool>,
    /// Per-pixel zone ID (`0` = unpainted/background, `1..=N` = zone ID).
    pub zone_mask: Vec<u8>,
}

impl ColorizerCanvas {
    /// Builds a colorizable shading canvas from an unpainted or undercoated miniature [`PixelMap`].
    pub fn from_pixel_map(map: &PixelMap) -> Self {
        let len = map.width * map.height;
        if len == 0 {
            return Self {
                width: map.width,
                height: map.height,
                original_argb: Vec::new(),
                shade: Vec::new(),
                is_foreground: Vec::new(),
                zone_mask: Vec::new(),
            };
        }

        let is_foreground = detect_foreground(map);
        let raw_lum: Vec<f64> = map
            .argb
            .iter()
            .map(|&p| argb_rgb(p).relative_luminance())
            .collect();
        let (l_low, l_med, l_high) = foreground_luminance_stats(&raw_lum, &is_foreground);
        let shade: Vec<f64> = raw_lum
            .iter()
            .map(|&l| {
                if l <= l_med {
                    let span = (l_med - l_low).max(0.05);
                    (0.05 + ((l - l_low) / span).clamp(0.0, 1.0) * 0.45).clamp(0.04, 0.50)
                } else {
                    let span = (l_high - l_med).max(0.05);
                    (0.50 + ((l - l_med) / span).clamp(0.0, 1.0) * 0.46).clamp(0.50, 0.96)
                }
            })
            .collect();

        Self {
            width: map.width,
            height: map.height,
            original_argb: map.argb.clone(),
            shade,
            is_foreground,
            zone_mask: vec![0; len],
        }
    }

    /// Reconstructs the unpainted original [`PixelMap`].
    pub fn original_pixel_map(&self) -> PixelMap {
        PixelMap {
            width: self.width,
            height: self.height,
            argb: self.original_argb.clone(),
        }
    }

    fn foreground_indices(&self) -> Vec<usize> {
        self.is_foreground
            .iter()
            .enumerate()
            .filter_map(|(idx, &fg)| fg.then_some(idx))
            .collect()
    }

    /// Automatically clusters foreground pixels into edge-aligned regions and assigns `zone_ids` top-to-bottom.
    pub fn auto_segment(&mut self, zones: &[SchemeZone]) {
        self.zone_mask.fill(0);
        if zones.is_empty() || self.width == 0 || self.height == 0 {
            return;
        }
        let fg_indices = self.foreground_indices();
        if fg_indices.is_empty() {
            return;
        }

        // Order zones top-to-bottom (keeping socle/base at bottom) onto proportional vertical anchors,
        // then propagate across edge-aware SLIC superpixels!
        let mut ordered: Vec<usize> = (0..zones.len()).collect();
        if let Some(pos) = zones.iter().position(|z| {
            let low = z.name.to_lowercase();
            low.contains("socle") || low.contains("base") || low.contains("plinth")
        }) {
            ordered.retain(|&i| i != pos);
            ordered.push(pos);
        }

        let min_y = fg_indices
            .iter()
            .map(|&i| (i / self.width) as f64 / (self.height.max(1) as f64))
            .fold(1.0_f64, f64::min);
        let max_y = fg_indices
            .iter()
            .map(|&i| (i / self.width) as f64 / (self.height.max(1) as f64))
            .fold(0.0_f64, f64::max);
        let span_y = (max_y - min_y).max(0.2);

        let anchors: Vec<(u8, f64, f64)> = ordered
            .iter()
            .enumerate()
            .map(|(rank, &zidx)| {
                let t = (rank as f64 + 0.5) / (ordered.len() as f64);
                (zones[zidx].id, 0.5, min_y + t * span_y)
            })
            .collect();
        self.apply_anchor_assignments(&anchors);
    }

    /// Propagates AI-detected normalized `(zone_id, x, y)` anchors across edge-aligned SLIC superpixels
    /// using geodesic step costs that resist crossing dark sculptural seams and edges.
    pub fn apply_anchor_assignments(&mut self, anchors: &[(u8, f64, f64)]) {
        self.zone_mask.fill(0);
        if anchors.is_empty() || self.width == 0 || self.height == 0 {
            return;
        }
        let fg_indices = self.foreground_indices();
        if fg_indices.is_empty() {
            return;
        }

        let graph = build_edge_aware_superpixels(
            self.width,
            self.height,
            &self.shade,
            &self.is_foreground,
            &fg_indices,
        );
        let SuperpixelGraph {
            labels,
            centers: super_info,
            adj,
        } = graph;
        if super_info.is_empty() {
            return;
        }

        let sp_count = super_info.len();
        let mut best_cost = vec![f64::MAX; sp_count];
        let mut best_zone = vec![0u8; sp_count];
        let mut heap: BinaryHeap<GeodesicNode> = BinaryHeap::new();

        for &(zid, ax, ay) in anchors {
            let ax = ax.clamp(0.02, 0.98);
            let ay = ay.clamp(0.02, 0.98);
            if let Some((start_sp, dist)) = super_info
                .iter()
                .enumerate()
                .filter(|(_, sp)| sp.count > 0)
                .map(|(sid, sp)| {
                    let dx = sp.x - ax;
                    let dy = sp.y - ay;
                    (sid, (dx * dx + dy * dy).sqrt())
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                let seed_cost = dist * 0.25;
                if seed_cost < best_cost[start_sp] {
                    best_cost[start_sp] = seed_cost;
                    best_zone[start_sp] = zid;
                    heap.push(GeodesicNode {
                        cost: seed_cost,
                        sp: start_sp,
                        zone_id: zid,
                    });
                }
            }
        }

        while let Some(GeodesicNode { cost, sp, zone_id }) = heap.pop() {
            if cost > best_cost[sp] + 1e-9 {
                continue;
            }
            for &(nbr, edge_cost) in &adj[sp] {
                let next_cost = cost + edge_cost;
                if next_cost < best_cost[nbr] {
                    best_cost[nbr] = next_cost;
                    best_zone[nbr] = zone_id;
                    heap.push(GeodesicNode {
                        cost: next_cost,
                        sp: nbr,
                        zone_id,
                    });
                }
            }
        }

        for &idx in &fg_indices {
            let sp = labels[idx];
            if sp < sp_count {
                self.zone_mask[idx] = best_zone[sp];
            }
        }

        self.smooth_mask_edges();
    }

    /// Smart sculpt-aware flood fill at `(cx, cy)` stopping along dark creases and bright edges.
    pub fn smart_fill(&mut self, cx: usize, cy: usize, zone_id: u8) -> bool {
        if cx >= self.width || cy >= self.height {
            return false;
        }
        let start = cy * self.width + cx;
        let respect_fg = self.is_foreground[start];
        let start_shade = self.shade[start];
        let max_dist_sq = ((self.width.max(self.height) as f64) * 0.48).powi(2);

        let mut visited = vec![false; self.width * self.height];
        let mut queue = VecDeque::new();
        visited[start] = true;
        queue.push_back((cx, cy));
        let mut changed = false;

        while let Some((x, y)) = queue.pop_front() {
            let idx = y * self.width + x;
            self.zone_mask[idx] = zone_id;
            changed = true;

            let neighbors = [
                (x.wrapping_sub(1), y, x > 0),
                (x + 1, y, x + 1 < self.width),
                (x, y.wrapping_sub(1), y > 0),
                (x, y + 1, y + 1 < self.height),
            ];
            for (nx, ny, ok) in neighbors {
                if !ok {
                    continue;
                }
                let nidx = ny * self.width + nx;
                if visited[nidx] {
                    continue;
                }
                if respect_fg && !self.is_foreground[nidx] {
                    continue;
                }
                let dx = nx as f64 - cx as f64;
                let dy = ny as f64 - cy as f64;
                if dx * dx + dy * dy > max_dist_sq {
                    continue;
                }
                if (self.shade[nidx] - start_shade).abs() <= 0.20 {
                    visited[nidx] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
        changed
    }

    /// Paints or erases (`zone_id = 0`) a circular disc centered at `(cx, cy)`.
    pub fn paint_disc(&mut self, cx: usize, cy: usize, radius: usize, zone_id: u8) -> bool {
        if cx >= self.width || cy >= self.height {
            return false;
        }
        let r = radius as isize;
        let r_sq = r * r;
        let x0 = (cx as isize - r).max(0) as usize;
        let x1 = (cx as isize + r).min(self.width as isize - 1) as usize;
        let y0 = (cy as isize - r).max(0) as usize;
        let y1 = (cy as isize + r).min(self.height as isize - 1) as usize;
        let mut changed = false;

        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as isize - cx as isize;
                let dy = y as isize - cy as isize;
                if dx * dx + dy * dy <= r_sq {
                    let idx = y * self.width + x;
                    self.zone_mask[idx] = zone_id;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Renders a glazed/contrast-tinted miniature [`PixelMap`] using the zone colors and `strength` (`0..=1`).
    pub fn render(&self, zones: &[SchemeZone], strength: f64) -> PixelMap {
        let strength = strength.clamp(0.0, 1.0);
        let mut zone_colors: Vec<Option<[f64; 3]>> = vec![None; 256];
        for z in zones {
            let c = z.display_rgb();
            zone_colors[z.id as usize] = Some([
                srgb_to_linear(c.r()),
                srgb_to_linear(c.g()),
                srgb_to_linear(c.b()),
            ]);
        }

        let mut out = Vec::with_capacity(self.original_argb.len());
        for (idx, &orig) in self.original_argb.iter().enumerate() {
            let zid = self.zone_mask[idx] as usize;
            let Some(lin_tint) = zone_colors.get(zid).and_then(|c| *c) else {
                out.push(orig);
                continue;
            };
            let v = self.shade[idx];
            let glazed = glaze_linear(lin_tint, v);
            let orig_rgb = argb_rgb(orig);
            let orig_lin = [
                srgb_to_linear(orig_rgb.r()),
                srgb_to_linear(orig_rgb.g()),
                srgb_to_linear(orig_rgb.b()),
            ];
            let r = linear_to_srgb(lerp(orig_lin[0], glazed[0], strength));
            let g = linear_to_srgb(lerp(orig_lin[1], glazed[1], strength));
            let b = linear_to_srgb(lerp(orig_lin[2], glazed[2], strength));
            out.push(pack_argb(r, g, b));
        }

        PixelMap {
            width: self.width,
            height: self.height,
            argb: out,
        }
    }

    fn smooth_mask_edges(&mut self) {
        if self.width < 3 || self.height < 3 {
            return;
        }
        let prev = self.zone_mask.clone();
        for y in 1..(self.height - 1) {
            for x in 1..(self.width - 1) {
                let idx = y * self.width + x;
                if prev[idx] == 0 {
                    continue;
                }
                let center = prev[idx];
                let neighbors = [
                    prev[idx - 1],
                    prev[idx + 1],
                    prev[idx - self.width],
                    prev[idx + self.width],
                ];
                let same = neighbors.iter().filter(|&&n| n == center).count();
                if same <= 1
                    && let Some(&dominant) = neighbors.iter().find(|&&n| n != 0 && n != center)
                {
                    let dom_count = neighbors.iter().filter(|&&n| n == dominant).count();
                    if dom_count >= 3 {
                        self.zone_mask[idx] = dominant;
                    }
                }
            }
        }
    }
}

/// Keeps the pixels that likely belong to the subject: only a central ellipse is considered, and
/// background colors (estimated from a strip along the image border) are dropped (CIE76 ΔE < 14). Returns the
/// original map when that would leave too little (subject touching every edge, flat images).
pub fn subject_pixels(map: &PixelMap) -> PixelMap {
    if map.width < 16 || map.height < 16 || map.argb.len() != map.width * map.height {
        return map.clone();
    }
    let strip = (map.width.min(map.height) * 6 / 100).max(2);
    let mut border = Vec::new();
    for y in 0..map.height {
        for x in 0..map.width {
            let edge = x < strip || y < strip || x >= map.width - strip || y >= map.height - strip;
            if edge {
                border.push(map.argb[y * map.width + x]);
            }
        }
    }
    let backdrop: Vec<crate::color::Lab> = ImagePalette::dominant(&square_map(border), 4)
        .into_iter()
        .filter(|d| d.share >= 0.08)
        .map(|d| d.color.to_lab())
        .collect();
    if backdrop.is_empty() {
        return map.clone();
    }

    let step = (map.width.max(map.height) / 240).max(1);
    let mut kept = Vec::new();
    let mut total = 0usize;
    for y in (0..map.height).step_by(step) {
        for x in (0..map.width).step_by(step) {
            // The subject is almost always centred: ignore the outer corners and sides.
            let nx = (x as f64 - map.width as f64 / 2.0) / (map.width as f64 * 0.42);
            let ny = (y as f64 - map.height as f64 / 2.0) / (map.height as f64 * 0.48);
            if nx * nx + ny * ny > 1.0 {
                continue;
            }
            total += 1;
            let px = map.argb[y * map.width + x];
            let lab = argb_to_rgb(px).to_lab();
            let near_backdrop = backdrop.iter().any(|b| {
                let (dl, da, db) = (lab.l - b.l, lab.a - b.a, lab.b - b.b);
                (dl * dl + da * da + db * db).sqrt() < 14.0
            });
            if !near_backdrop {
                kept.push(px);
            }
        }
    }
    if kept.len() * 100 < total * 12 {
        return map.clone();
    }
    square_map(kept)
}

fn argb_to_rgb(px: u32) -> Rgb {
    Rgb::new(
        ((px >> 16) & 0xFF) as f64 / 255.0,
        ((px >> 8) & 0xFF) as f64 / 255.0,
        (px & 0xFF) as f64 / 255.0,
    )
}

/// Packs a flat pixel list into a roughly square [`PixelMap`] (dropping the incomplete last row).
fn square_map(mut pixels: Vec<u32>) -> PixelMap {
    let width = ((pixels.len() as f64).sqrt().ceil() as usize).max(1);
    let height = (pixels.len() / width).max(1);
    pixels.resize(width * height, 0xFF00_0000);
    PixelMap {
        width,
        height,
        argb: pixels,
    }
}

/// Extracts up to `max_colors` vibrant, deduplicated colors from reference [`PixelMap`] images,
/// ignoring the backdrop (see [`subject_pixels`]) so the subject's own colors come first.
pub fn extract_reference_colors(maps: &[PixelMap], max_colors: usize) -> Vec<Rgb> {
    let mut picked: Vec<Rgb> = Vec::new();
    for map in maps {
        let dominants = ImagePalette::dominant(&subject_pixels(map), 7);
        let chromatic: Vec<Rgb> = dominants
            .iter()
            // Specks (< 5 % of the subject) are usually leftover backdrop or reflections.
            .filter(|d| d.share >= 0.05)
            .map(|d| d.color)
            .filter(|c| {
                let lab = c.to_lab();
                let chroma = (lab.a * lab.a + lab.b * lab.b).sqrt();
                // Skip blown-out white or pure studio black backdrop unless few poles exist.
                (lab.l > 8.0 && lab.l < 95.0) || chroma > 8.0
            })
            .collect();
        let pool: Vec<Rgb> = if chromatic.is_empty() {
            dominants.into_iter().map(|d| d.color).collect()
        } else {
            chromatic
        };

        for color in pool {
            if picked.iter().all(|p| delta_e_2000(*p, color) >= 12.0) {
                picked.push(color);
                if picked.len() >= max_colors {
                    return picked;
                }
            }
        }
    }
    picked
}

/// Painter / material color names that image models recognise reliably, with reference sRGB.
const NAMED_COLORS: &[(&str, &str)] = &[
    // Neutrals
    ("pure white", "#F7F7F5"),
    ("off-white", "#E9E6DD"),
    ("ash grey", "#B2BEB5"),
    ("stone grey", "#8C8A84"),
    ("slate grey", "#6D7378"),
    ("gunmetal grey", "#3E4449"),
    ("charcoal", "#2E2F31"),
    ("black", "#141414"),
    // Bone, ivory, flesh
    ("ivory", "#EFE6CF"),
    ("bone white", "#DDD3BC"),
    ("parchment", "#D6C7A1"),
    ("pale flesh", "#E9C2A6"),
    ("tan skin", "#C69A76"),
    ("warm tan", "#B9845F"),
    // Browns and earths
    ("khaki", "#A89A6E"),
    ("raw sienna", "#B5733C"),
    ("ochre", "#C98F2C"),
    ("burnt sienna", "#934A2D"),
    ("chestnut brown", "#7B4A33"),
    ("burnt umber", "#5C3A2A"),
    ("raw umber", "#6E5A43"),
    ("taupe", "#8B7B6E"),
    ("sepia brown", "#4E3B2E"),
    ("dark chocolate brown", "#3A2A22"),
    ("leather brown", "#6B4A35"),
    // Reds, pinks
    ("oxblood red", "#5C1A1B"),
    ("burgundy", "#6E1E2E"),
    ("crimson", "#A3162B"),
    ("scarlet red", "#C8261E"),
    ("rust red", "#9A3F23"),
    ("salmon pink", "#E39486"),
    ("rose pink", "#C8768A"),
    // Oranges, yellows
    ("burnt orange", "#C2571E"),
    ("orange", "#E07B24"),
    ("golden yellow", "#E0B12E"),
    ("lemon yellow", "#EBDD4C"),
    ("sand", "#CDB98D"),
    // Metals
    ("gold", "#C9A23B"),
    ("brass", "#B39B52"),
    ("bronze", "#8C6239"),
    ("copper", "#B26B3D"),
    ("silver", "#B8BCC0"),
    // Greens
    ("olive drab", "#5B5A32"),
    ("moss green", "#69753A"),
    ("forest green", "#2F5233"),
    ("emerald green", "#1F7A4D"),
    ("sage green", "#93A487"),
    ("verdigris", "#4E9A8E"),
    // Blues, teals
    ("teal", "#25706D"),
    ("turquoise", "#3FA7A3"),
    ("sky blue", "#86B6DA"),
    ("steel blue", "#4F7397"),
    ("cobalt blue", "#2353A8"),
    ("ultramarine blue", "#2E3D9A"),
    ("prussian blue", "#1D3352"),
    ("navy blue", "#1C2547"),
    // Purples
    ("lavender", "#A99BC8"),
    ("violet", "#6A4C9C"),
    ("deep purple", "#3F2650"),
    ("magenta", "#B23A86"),
];

/// Describes a color with the nearest painter / material name (`"burnt umber"`, `"bone white"`,
/// `"cobalt blue"`), adding `dark` / `light` when the color is clearly off that reference. Image
/// models read these names far more accurately than hex codes or coarse hue words.
pub fn describe_color_en(color: Rgb) -> String {
    let target = color.to_lab();
    let mut best: Option<(&str, f64, f64)> = None;
    for (name, hex) in NAMED_COLORS {
        let Ok(reference) = Rgb::of_hex(hex) else {
            continue;
        };
        let d = delta_e_2000(color, reference);
        if best.is_none_or(|(_, bd, _)| d < bd) {
            best = Some((name, d, reference.to_lab().l));
        }
    }
    let Some((name, _, ref_l)) = best else {
        return color.to_hex();
    };
    let dl = target.l - ref_l;
    if dl < -12.0 && !name.starts_with("dark") && name != "black" {
        format!("dark {name}")
    } else if dl > 12.0 && !name.starts_with("pale") && !name.contains("white") {
        format!("light {name}")
    } else {
        name.to_string()
    }
}

/// English label for a scheme zone name (`"Visage / Peau"` → `"Face / Skin"`), for image prompts.
pub fn zone_name_en(name: &str) -> String {
    infer_zone_label(name, 0, Locale::En)
}

/// Parses a user scheme description (`"armure bleu impérial, cape rouge, or NMM"`) into `(zone_name, Rgb, source)`.
pub fn parse_scheme_text(text: &str, locale: Locale) -> Vec<(String, Rgb, String)> {
    let clauses = split_clauses(text);
    let mut out = Vec::new();
    for (idx, raw) in clauses.into_iter().enumerate() {
        let cleaned = raw.trim();
        if cleaned.is_empty() {
            continue;
        }
        let hex_color = extract_inline_hex(cleaned);
        let color = hex_color.or_else(|| infer_color_from_keywords(cleaned));
        if let Some(rgb) = color {
            let label = infer_zone_label(cleaned, idx, locale);
            out.push((
                label,
                rgb,
                locale.tr("Texte", "Prompt").to_string(),
            ));
        }
    }
    out
}

/// Builds an initial list of [`SchemeZone`]s combining text prompt, reference images, and active palette paints.
pub fn propose_scheme(
    ref_maps: &[PixelMap],
    text: &str,
    candidates: &[Paint],
    constrain_to_palette: bool,
    locale: Locale,
) -> Vec<SchemeZone> {
    let mut zones: Vec<SchemeZone> = Vec::new();
    let parsed_text = parse_scheme_text(text, locale);
    let ref_colors = extract_reference_colors(ref_maps, 6);

    for (name, rgb, source) in parsed_text {
        if zones.len() >= 6 {
            break;
        }
        let id = (zones.len() + 1) as u8;
        let mut z = SchemeZone {
            id,
            name,
            raw_hex: rgb.to_hex(),
            color_hex: rgb.to_hex(),
            source,
            mix: None,
        };
        z.resolve_with_palette(candidates, constrain_to_palette);
        zones.push(z);
    }

    let default_names_fr = ["Armure / Corps", "Cape / Tissu", "Métal / Détails", "Cuir / Bois", "Visage / Accent", "Socle"];
    let default_names_en = ["Armor / Body", "Cloak / Cloth", "Metal / Trim", "Leather / Wood", "Face / Accent", "Base"];
    for (i, rgb) in ref_colors.into_iter().enumerate() {
        if zones.len() >= 6 {
            break;
        }
        let already_covered = zones
            .iter()
            .any(|z| delta_e_2000(z.display_rgb(), rgb) < 11.0);
        if already_covered && !zones.is_empty() {
            continue;
        }
        let id = (zones.len() + 1) as u8;
        let fallback_name = match locale {
            Locale::Fr => default_names_fr.get(i).copied().unwrap_or("Zone"),
            Locale::En => default_names_en.get(i).copied().unwrap_or("Zone"),
        };
        let mut z = SchemeZone {
            id,
            name: fallback_name.to_string(),
            raw_hex: rgb.to_hex(),
            color_hex: rgb.to_hex(),
            source: locale.tr("Image de réf.", "Ref. image").to_string(),
            mix: None,
        };
        z.resolve_with_palette(candidates, constrain_to_palette);
        zones.push(z);
    }

    // Fallback: if neither text nor ref images yielded anything, build a balanced starter scheme.
    if zones.is_empty() {
        for (name, rgb, source) in parse_scheme_text(SchemePreset::ImperialGuard.sample_prompt(locale), locale) {
            if zones.len() >= 6 {
                break;
            }
            let id = (zones.len() + 1) as u8;
            let mut z = SchemeZone {
                id,
                name,
                raw_hex: rgb.to_hex(),
                color_hex: rgb.to_hex(),
                source,
                mix: None,
            };
            z.resolve_with_palette(candidates, constrain_to_palette);
            zones.push(z);
        }
    }

    zones
}

/// Generates a synthetic grey-zenithal unpainted miniature [`PixelMap`] (`280×340`) for testing and instant demo.
pub fn demo_unpainted_miniature() -> PixelMap {
    let w = 280usize;
    let h = 340usize;
    let mut argb = Vec::with_capacity(w * h);
    let cx = w as f64 * 0.5;

    for y in 0..h {
        let fy = y as f64 / h as f64;
        for x in 0..w {
            let fx = (x as f64 - cx) / (w as f64 * 0.5);
            // Studio background gradient
            let bg = 24.0 + (1.0 - fy) * 14.0;
            let val = miniature_silhouette_value(fx, fy);
            let lum = if let Some(v) = val {
                // Realistic grey zenithal primer undercoat shading
                let zenith = (1.0 - fy) * 0.25 + 0.75;
                (38.0 + v * zenith * 195.0).clamp(28.0, 244.0)
            } else {
                bg
            };
            let c = lum.round() as u32;
            argb.push(0xFF00_0000 | (c << 16) | ((c.saturating_sub(1)) << 8) | c);
        }
    }
    PixelMap {
        width: w,
        height: h,
        argb,
    }
}

fn miniature_silhouette_value(fx: f64, fy: f64) -> Option<f64> {
    // Head / helmet
    let h_dist = ((fx / 0.14).powi(2) + ((fy - 0.18) / 0.085).powi(2)).sqrt();
    if h_dist < 1.0 {
        let dome = (1.0 - h_dist * h_dist).sqrt();
        let visor = if (fy - 0.19).abs() < 0.015 && fx.abs() < 0.09 {
            0.35
        } else {
            1.0
        };
        return Some((0.35 + dome * 0.65) * visor);
    }

    // Left / right pauldrons
    for side in [-1.0_f64, 1.0_f64] {
        let px = (fx - side * 0.25) / 0.14;
        let py = (fy - 0.34) / 0.095;
        let d = (px * px + py * py).sqrt();
        if d < 1.0 {
            let dome = (1.0 - d * d).sqrt();
            return Some(0.32 + dome * 0.68);
        }
    }

    // Torso / chest plate
    if (0.27..=0.58).contains(&fy) {
        let half_w = 0.23 - (fy - 0.27) * 0.14;
        if fx.abs() < half_w {
            let cyl = (1.0 - (fx / half_w).powi(2)).sqrt();
            let belt = if (fy - 0.54).abs() < 0.025 { 0.48 } else { 1.0 };
            return Some((0.28 + cyl * 0.68) * belt);
        }
    }

    // Flowing cloak behind legs & torso
    if (0.34..=0.80).contains(&fy) {
        let half_w = 0.24 + (fy - 0.34) * 0.34;
        if fx.abs() < half_w {
            let folds = 0.5 + 0.5 * (fx * 18.0).cos();
            let shade = 0.30 + folds * 0.55;
            return Some(shade * (1.0 - (fy - 0.34) * 0.25));
        }
    }

    // Vertical sword blade on right side
    if fx > 0.33 && fx < 0.39 && (0.22..=0.72).contains(&fy) {
        let ridge = 1.0 - ((fx - 0.36).abs() / 0.03);
        return Some(0.45 + ridge * 0.52);
    }

    // Sculpted round plinth base
    if (0.80..=0.92).contains(&fy) {
        let base_rx = 0.44;
        let py = (fy - 0.84) / 0.075;
        if (fx / base_rx).powi(2) + py.powi(2) < 1.0 {
            let bevel = 1.0 - py.abs() * 0.45;
            return Some(0.26 + bevel * 0.40);
        }
    }

    None
}

fn glaze_linear(tint: [f64; 3], v: f64) -> [f64; 3] {
    // Preserve paint saturation cleanly across shadows, midtones, and specular edge highlights.
    if v < 0.50 {
        let t = (v / 0.50).clamp(0.0, 1.0).powf(0.85);
        let mul = 0.24 + t * 0.76;
        [
            tint[0] * mul,
            tint[1] * mul * 0.98,
            tint[2] * (mul * 1.03).min(1.0),
        ]
    } else if v <= 0.84 {
        let t = ((v - 0.50) / 0.34).clamp(0.0, 1.0);
        let mul = 1.0 + t * 0.32;
        [
            lerp(tint[0] * mul, 0.98, t * 0.14).min(1.0),
            lerp(tint[1] * mul, 0.97, t * 0.14).min(1.0),
            lerp(tint[2] * mul, 0.94, t * 0.14).min(1.0),
        ]
    } else {
        let t = ((v - 0.84) / 0.16).clamp(0.0, 1.0).powf(1.2) * 0.62;
        [
            lerp((tint[0] * 1.32).min(1.0), 0.99, t),
            lerp((tint[1] * 1.32).min(1.0), 0.98, t),
            lerp((tint[2] * 1.32).min(1.0), 0.95, t),
        ]
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn argb_rgb(packed: u32) -> Rgb {
    Rgb::new(
        ((packed >> 16) & 0xFF) as f64 / 255.0,
        ((packed >> 8) & 0xFF) as f64 / 255.0,
        (packed & 0xFF) as f64 / 255.0,
    )
}

fn pack_argb(r: f64, g: f64, b: f64) -> u32 {
    let ri = (r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let gi = (g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let bi = (b.clamp(0.0, 1.0) * 255.0).round() as u32;
    0xFF00_0000 | (ri << 16) | (gi << 8) | bi
}

fn rgb_dist(a: Rgb, b: Rgb) -> f64 {
    let dr = a.r() - b.r();
    let dg = a.g() - b.g();
    let db = a.b() - b.b();
    (dr * dr + dg * dg + db * db).sqrt()
}

fn detect_foreground(map: &PixelMap) -> Vec<bool> {
    let w = map.width;
    let h = map.height;
    let len = w * h;
    if w < 4 || h < 4 {
        return vec![true; len];
    }

    // Divide each outer edge into 8 local reference samples so photos with a distinct table + wall
    // gradient still strip background cleanly without eating a contrasting center miniature.
    let mut border_bins: Vec<(usize, usize, Rgb)> = Vec::new();
    let step_x = (w / 8).max(1);
    for bx in (0..w).step_by(step_x) {
        border_bins.push((bx, 0, argb_rgb(map.argb[bx])));
        border_bins.push((bx, h - 1, argb_rgb(map.argb[(h - 1) * w + bx])));
    }
    let step_y = (h / 8).max(1);
    for by in (0..h).step_by(step_y) {
        border_bins.push((0, by, argb_rgb(map.argb[by * w])));
        border_bins.push((w - 1, by, argb_rgb(map.argb[by * w + (w - 1)])));
    }

    let nearest_border_color = |x: usize, y: usize| -> Rgb {
        border_bins
            .iter()
            .min_by_key(|&&(bx, by, _)| {
                let dx = bx as isize - x as isize;
                let dy = by as isize - y as isize;
                dx * dx + dy * dy
            })
            .map(|&(_, _, c)| c)
            .unwrap_or_else(|| argb_rgb(map.argb[0]))
    };

    let mut is_bg = vec![false; len];
    let mut queue = VecDeque::new();

    for x in 0..w {
        for y in [0, h - 1] {
            let idx = y * w + x;
            if !is_bg[idx] && rgb_dist(argb_rgb(map.argb[idx]), nearest_border_color(x, y)) <= 0.14 {
                is_bg[idx] = true;
                queue.push_back((x, y));
            }
        }
    }
    for y in 0..h {
        for x in [0, w - 1] {
            let idx = y * w + x;
            if !is_bg[idx] && rgb_dist(argb_rgb(map.argb[idx]), nearest_border_color(x, y)) <= 0.14 {
                is_bg[idx] = true;
                queue.push_back((x, y));
            }
        }
    }

    while let Some((x, y)) = queue.pop_front() {
        let cur_c = argb_rgb(map.argb[y * w + x]);
        let neighbors = [
            (x.wrapping_sub(1), y, x > 0),
            (x + 1, y, x + 1 < w),
            (x, y.wrapping_sub(1), y > 0),
            (x, y + 1, y + 1 < h),
        ];
        for (nx, ny, ok) in neighbors {
            if !ok {
                continue;
            }
            let nidx = ny * w + nx;
            if is_bg[nidx] {
                continue;
            }
            let next_c = argb_rgb(map.argb[nidx]);
            // Continue across smooth background gradients, but stop hard at sculpt boundaries.
            if rgb_dist(cur_c, next_c) <= 0.055
                && rgb_dist(next_c, nearest_border_color(nx, ny)) <= 0.25
            {
                is_bg[nidx] = true;
                queue.push_back((nx, ny));
            }
        }
    }

    let fg: Vec<bool> = is_bg.iter().map(|&b| !b).collect();
    let fg_count = fg.iter().filter(|&&f| f).count();
    if fg_count < len / 20 || fg_count > (len * 97) / 100 {
        vec![true; len]
    } else {
        fg
    }
}

fn foreground_luminance_stats(lum: &[f64], is_fg: &[bool]) -> (f64, f64, f64) {
    let mut vals: Vec<f64> = lum
        .iter()
        .zip(is_fg.iter())
        .filter_map(|(&l, &fg)| fg.then_some(l))
        .collect();
    if vals.is_empty() {
        return (0.05, 0.50, 0.95);
    }
    vals.sort_by(f64::total_cmp);
    let lo_idx = (vals.len() * 3) / 100;
    let med_idx = vals.len() / 2;
    let hi_idx = ((vals.len() * 97) / 100).min(vals.len() - 1);
    (vals[lo_idx], vals[med_idx], vals[hi_idx])
}

#[derive(Clone, Copy)]
struct SuperpixelCenter {
    x: f64,
    y: f64,
    l: f64,
    count: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct GeodesicNode {
    cost: f64,
    sp: usize,
    zone_id: u8,
}

impl Eq for GeodesicNode {}

impl Ord for GeodesicNode {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse order for min-heap
        other.cost.total_cmp(&self.cost)
    }
}

impl PartialOrd for GeodesicNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct SuperpixelGraph {
    labels: Vec<usize>,
    centers: Vec<SuperpixelCenter>,
    adj: Vec<Vec<(usize, f64)>>,
}

/// Builds ~160 compact edge-aligned superpixels and their boundary-weighted adjacency graph.
fn build_edge_aware_superpixels(
    w: usize,
    h: usize,
    shade: &[f64],
    is_fg: &[bool],
    fg_indices: &[usize],
) -> SuperpixelGraph {
    let target_sp = fg_indices.len().clamp(1, 160);
    let step = (fg_indices.len() / target_sp).max(1);
    let mut centers: Vec<SuperpixelCenter> = fg_indices
        .iter()
        .step_by(step)
        .take(target_sp)
        .map(|&idx| SuperpixelCenter {
            x: (idx % w) as f64 / (w.max(1) as f64),
            y: (idx / w) as f64 / (h.max(1) as f64),
            l: shade[idx],
            count: 0,
        })
        .collect();
    let k = centers.len();
    let mut labels = vec![usize::MAX; w * h];
    let inv_w = 1.0 / (w.max(1) as f64);
    let inv_h = 1.0 / (h.max(1) as f64);

    // 5 fast SLIC-style assignment & update iterations (tight spatial locality keeps regions crisp).
    for _ in 0..5 {
        for &idx in fg_indices {
            let fx = (idx % w) as f64 * inv_w;
            let fy = (idx / w) as f64 * inv_h;
            let fl = shade[idx];
            let mut best_sp = 0usize;
            let mut best_d = f64::MAX;
            for (sid, c) in centers.iter().enumerate() {
                let dx = fx - c.x;
                let dy = fy - c.y;
                if dx.abs() > 0.18 || dy.abs() > 0.18 {
                    continue;
                }
                let dl = fl - c.l;
                let d = (dx * dx + dy * dy) * 14.0 + dl * dl * 2.2;
                if d < best_d {
                    best_d = d;
                    best_sp = sid;
                }
            }
            if best_d == f64::MAX {
                for (sid, c) in centers.iter().enumerate() {
                    let dx = fx - c.x;
                    let dy = fy - c.y;
                    let dl = fl - c.l;
                    let d = (dx * dx + dy * dy) * 14.0 + dl * dl * 2.2;
                    if d < best_d {
                        best_d = d;
                        best_sp = sid;
                    }
                }
            }
            labels[idx] = best_sp;
        }

        let mut sx = vec![0.0; k];
        let mut sy = vec![0.0; k];
        let mut sl = vec![0.0; k];
        let mut counts = vec![0usize; k];
        for &idx in fg_indices {
            let sid = labels[idx];
            sx[sid] += (idx % w) as f64 * inv_w;
            sy[sid] += (idx / w) as f64 * inv_h;
            sl[sid] += shade[idx];
            counts[sid] += 1;
        }
        for (sid, c) in centers.iter_mut().enumerate() {
            c.count = counts[sid];
            if counts[sid] > 0 {
                let n = counts[sid] as f64;
                c.x = sx[sid] / n;
                c.y = sy[sid] / n;
                c.l = sl[sid] / n;
            }
        }
    }

    // Build boundary-weighted superpixel adjacency graph from adjacent foreground pixels.
    let mut boundary_acc: Vec<Vec<(usize, f64, usize)>> = vec![Vec::new(); k];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if !is_fg[idx] {
                continue;
            }
            let sp_a = labels[idx];
            if sp_a >= k {
                continue;
            }
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if nx >= w || ny >= h {
                    continue;
                }
                let nidx = ny * w + nx;
                if !is_fg[nidx] {
                    continue;
                }
                let sp_b = labels[nidx];
                if sp_b >= k || sp_a == sp_b {
                    continue;
                }
                let edge_jump = (shade[idx] - shade[nidx]).abs();
                for (u, v) in [(sp_a, sp_b), (sp_b, sp_a)] {
                    if let Some(entry) = boundary_acc[u].iter_mut().find(|e| e.0 == v) {
                        entry.1 += edge_jump;
                        entry.2 += 1;
                    } else {
                        boundary_acc[u].push((v, edge_jump, 1));
                    }
                }
            }
        }
    }

    let adj: Vec<Vec<(usize, f64)>> = boundary_acc
        .into_iter()
        .enumerate()
        .map(|(u, nbrs)| {
            nbrs.into_iter()
                .map(|(v, sum_jump, cnt)| {
                    let mean_jump = sum_jump / (cnt.max(1) as f64);
                    let lum_diff = (centers[u].l - centers[v].l).abs();
                    let dx = centers[u].x - centers[v].x;
                    let dy = centers[u].y - centers[v].y;
                    let sp_dist = (dx * dx + dy * dy).sqrt();
                    let cost = sp_dist + lum_diff * 3.5 + mean_jump * 5.0;
                    (v, cost)
                })
                .collect()
        })
        .collect();

    SuperpixelGraph {
        labels,
        centers,
        adj,
    }
}

fn split_clauses(text: &str) -> Vec<String> {
    let normalized = text
        .replace(['\n', ';', '+'], ",")
        .replace(" et ", ",")
        .replace(" and ", ",");
    normalized.split(',').map(|s| s.trim().to_string()).collect()
}

fn extract_inline_hex(clause: &str) -> Option<Rgb> {
    for token in clause.split_whitespace() {
        let trimmed = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '#');
        if trimmed.starts_with('#')
            && let Ok(rgb) = Rgb::of_hex(trimmed)
        {
            return Some(rgb);
        }
    }
    None
}

fn infer_color_from_keywords(clause: &str) -> Option<Rgb> {
    let low = fold_str(&clause.to_lowercase());
    let base = COLOR_LEXICON
        .iter()
        .find(|(kw, _)| contains_word(&low, kw))
        .map(|(_, hex)| *hex)
        .and_then(|hex| Rgb::of_hex(hex).ok())?;

    let darker = ["fonce", "sombre", "dark", "deep", "nuit", "night"]
        .iter()
        .any(|m| contains_word(&low, m));
    let lighter = ["clair", "pale", "light", "pastel", "ivoire"]
        .iter()
        .any(|m| contains_word(&low, m));

    if darker {
        Some(Rgb::new(base.r() * 0.62, base.g() * 0.62, base.b() * 0.62))
    } else if lighter {
        Some(Rgb::new(
            lerp(base.r(), 0.96, 0.42),
            lerp(base.g(), 0.95, 0.42),
            lerp(base.b(), 0.92, 0.42),
        ))
    } else {
        Some(base)
    }
}

fn infer_zone_label(clause: &str, idx: usize, locale: Locale) -> String {
    let low = fold_str(&clause.to_lowercase());
    for (kw, fr, en) in ZONE_NOUNS {
        if contains_word(&low, kw) {
            return locale.tr(fr, en).to_string();
        }
    }
    let words: Vec<&str> = clause
        .split_whitespace()
        .filter(|w| !w.starts_with('#'))
        .take(3)
        .collect();
    if words.is_empty() {
        format!("{} {}", locale.tr("Zone", "Zone"), idx + 1)
    } else {
        let mut s = words.join(" ");
        if let Some(first) = s.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        s
    }
}

fn contains_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token == word)
}

fn fold_str(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

const COLOR_LEXICON: &[(&str, &str)] = &[
    ("peau", "#C98F72"),
    ("chair", "#C98F72"),
    ("skin", "#C98F72"),
    ("flesh", "#C98F72"),
    ("visage", "#C98F72"),
    ("or", "#D4A338"),
    ("gold", "#D4A338"),
    ("laiton", "#B99543"),
    ("brass", "#B99543"),
    ("bronze", "#9A6238"),
    ("cuivre", "#B86743"),
    ("copper", "#B86743"),
    ("acier", "#8C98A6"),
    ("steel", "#8C98A6"),
    ("argent", "#B4BCC4"),
    ("silver", "#B4BCC4"),
    ("fer", "#5C636B"),
    ("iron", "#5C636B"),
    ("bleu", "#2B568A"),
    ("blue", "#2B568A"),
    ("cobalt", "#29549E"),
    ("outremer", "#23438E"),
    ("imperial", "#244A7D"),
    ("turquoise", "#238A83"),
    ("teal", "#238A83"),
    ("cyan", "#2E9BB0"),
    ("plasma", "#3BC4E2"),
    ("rouge", "#A92B29"),
    ("red", "#A92B29"),
    ("ecarlate", "#C23329"),
    ("scarlet", "#C23329"),
    ("cramoisi", "#8B2232"),
    ("crimson", "#8B2232"),
    ("bordeaux", "#6D232E"),
    ("vert", "#3F6D45"),
    ("green", "#3F6D45"),
    ("olive", "#55633A"),
    ("emeraude", "#257D58"),
    ("emerald", "#257D58"),
    ("mousse", "#4E683B"),
    ("moss", "#4E683B"),
    ("jaune", "#DDB035"),
    ("yellow", "#DDB035"),
    ("ocre", "#C68D38"),
    ("ochre", "#C68D38"),
    ("orange", "#CC642B"),
    ("rouille", "#9E4725"),
    ("rust", "#9E4725"),
    ("violet", "#6A407D"),
    ("purple", "#6A407D"),
    ("magenta", "#9E356B"),
    ("rose", "#C77484"),
    ("pink", "#C77484"),
    ("cuir", "#73462E"),
    ("leather", "#73462E"),
    ("brun", "#6E4632"),
    ("brown", "#6E4632"),
    ("bois", "#7A5236"),
    ("wood", "#7A5236"),
    ("boue", "#5A4634"),
    ("mud", "#5A4634"),
    ("terre", "#5B3C2B"),
    ("os", "#DDD1B8"),
    ("bone", "#DDD1B8"),
    ("ivoire", "#EAE1CB"),
    ("ivory", "#EAE1CB"),
    ("parchemin", "#DFD0AE"),
    ("parchment", "#DFD0AE"),
    ("beige", "#CBB998"),
    ("noir", "#242428"),
    ("black", "#242428"),
    ("charbon", "#2E2F34"),
    ("blanc", "#EDEAE2"),
    ("white", "#EDEAE2"),
    ("gris", "#787B82"),
    ("grey", "#787B82"),
    ("gray", "#787B82"),
    ("pierre", "#7C7E80"),
    ("stone", "#7C7E80"),
    ("drab", "#5D6544"),
];

const ZONE_NOUNS: &[(&str, &str, &str)] = &[
    // Accessories first: "anneaux des cornes" is about the rings, not the horns.
    ("anneau", "Anneaux", "Rings"),
    ("anneaux", "Anneaux", "Rings"),
    ("ring", "Anneaux", "Rings"),
    ("rings", "Anneaux", "Rings"),
    ("bracelet", "Bracelets", "Bracers"),
    ("bracelets", "Bracelets", "Bracers"),
    ("ceinture", "Ceinture", "Belt"),
    ("belt", "Ceinture", "Belt"),
    ("bijou", "Bijoux", "Jewelry"),
    ("bijoux", "Bijoux", "Jewelry"),
    ("tatouage", "Tatouages", "Tattoos"),
    ("tatouages", "Tatouages", "Tattoos"),
    ("tattoo", "Tatouages", "Tattoos"),
    ("tattoos", "Tatouages", "Tattoos"),
    ("corne", "Cornes", "Horns"),
    ("cornes", "Cornes", "Horns"),
    ("horn", "Cornes", "Horns"),
    ("horns", "Cornes", "Horns"),
    ("barbe", "Barbe", "Beard"),
    ("beard", "Barbe", "Beard"),
    ("cheveux", "Cheveux", "Hair"),
    ("hair", "Cheveux", "Hair"),
    ("fourrure", "Fourrure", "Fur"),
    ("fur", "Fourrure", "Fur"),
    ("plumes", "Plumes", "Feathers"),
    ("feathers", "Plumes", "Feathers"),
    ("yeux", "Yeux", "Eyes"),
    ("oeil", "Yeux", "Eyes"),
    ("eyes", "Yeux", "Eyes"),
    ("dents", "Dents", "Teeth"),
    ("teeth", "Dents", "Teeth"),
    ("griffes", "Griffes", "Claws"),
    ("claws", "Griffes", "Claws"),
    ("ongles", "Ongles", "Nails"),
    ("metal", "Métal", "Metal"),
    ("os", "Os", "Bone"),
    ("bone", "Os", "Bone"),
    ("visage", "Visage / Peau", "Face / Skin"),
    ("peau", "Peau", "Skin"),
    ("skin", "Peau", "Skin"),
    ("face", "Visage / Peau", "Face / Skin"),
    ("casque", "Casque / Tête", "Helmet / Head"),
    ("helmet", "Casque / Tête", "Helmet / Head"),
    ("armure", "Armure", "Armor"),
    ("armor", "Armure", "Armor"),
    ("blindage", "Blindage", "Armor"),
    ("plastron", "Plastron", "Breastplate"),
    ("cape", "Cape", "Cloak"),
    ("cloak", "Cape", "Cloak"),
    ("tunique", "Tunique", "Tunic"),
    ("tunic", "Tunique", "Tunic"),
    ("tabard", "Tabard", "Tabard"),
    ("ornement", "Ornements", "Trim"),
    ("bordure", "Bordures", "Trim"),
    ("trim", "Bordures", "Trim"),
    ("arme", "Arme / Lame", "Weapon / Blade"),
    ("lame", "Lame", "Blade"),
    ("blade", "Lame", "Blade"),
    ("cuir", "Cuir", "Leather"),
    ("leather", "Cuir", "Leather"),
    ("sacoche", "Cuir / Sacoches", "Leather / Pouches"),
    ("botte", "Bottes", "Boots"),
    ("boots", "Bottes", "Boots"),
    ("parchemin", "Parchemin", "Parchment"),
    ("parchment", "Parchemin", "Parchment"),
    ("socle", "Socle", "Base"),
    ("base", "Socle", "Base"),
    ("pierre", "Pierre / Rocher", "Stone / Rock"),
    ("roche", "Pierre / Rocher", "Stone / Rock"),
    ("rocher", "Pierre / Rocher", "Stone / Rock"),
    ("rock", "Pierre / Rocher", "Stone / Rock"),
    ("stone", "Pierre / Rocher", "Stone / Rock"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::PaintSystem;

    #[test]
    fn colors_are_described_in_plain_english() {
        let d = |hex: &str| describe_color_en(Rgb::of_hex(hex).unwrap());
        assert_eq!(d("#FFFFFF"), "pure white");
        assert_eq!(d("#000000"), "black");
        assert!(d("#808080").contains("grey"), "{}", d("#808080"));
        assert!(d("#D02020").contains("red"), "{}", d("#D02020"));
        assert!(d("#8B4513").contains("brown") || d("#8B4513").contains("sienna"), "{}", d("#8B4513"));
        assert!(d("#1F2A6B").contains("blue"), "{}", d("#1F2A6B"));
        assert!(d("#EDE3C8").contains("ivory") || d("#EDE3C8").contains("bone"), "{}", d("#EDE3C8"));
        assert!(d("#2E7D32").contains("green"), "{}", d("#2E7D32"));
        assert!(d("#C9A227").contains("gold") || d("#C9A227").contains("ochre"), "{}", d("#C9A227"));
    }

    #[test]
    fn zone_names_translate_to_english_for_prompts() {
        assert_eq!(zone_name_en("Visage / Peau"), "Face / Skin");
        assert_eq!(zone_name_en("Cape"), "Cloak");
        assert_eq!(zone_name_en("Cornes os"), "Horns");
        assert_eq!(zone_name_en("Anneaux des cornes"), "Rings");
        assert_eq!(zone_name_en("Métal / Détails"), "Metal");
    }

    #[test]
    fn text_prompt_parses_french_english_and_hex() {
        let zones = parse_scheme_text(
            "Visage peau chaude, cape rouge foncé, armure #244A7D, socle pierre",
            Locale::Fr,
        );
        assert_eq!(zones.len(), 4);
        assert_eq!(zones[0].0, "Visage / Peau");
        assert_eq!(zones[1].0, "Cape");
        assert_eq!(zones[2].1.to_hex(), "#244A7D");
        assert_eq!(zones[3].0, "Socle");
        // Dark modifier lowers luminance vs pure scarlet/red
        let pure_red = Rgb::of_hex("#A92B29").unwrap();
        assert!(zones[1].1.relative_luminance() < pure_red.relative_luminance());
    }

    #[test]
    fn demo_miniature_segments_and_renders_clean_color_contrast() {
        let demo = demo_unpainted_miniature();
        let mut canvas = ColorizerCanvas::from_pixel_map(&demo);
        assert!(canvas.is_foreground.iter().filter(|&&f| f).count() > 5000);

        let zones = propose_scheme(
            &[],
            "Casque or, armure bleu impérial, cape rouge écarlate, socle pierre",
            &[],
            false,
            Locale::Fr,
        );
        assert_eq!(zones.len(), 4);
        canvas.auto_segment(&zones);
        assert!(canvas.zone_mask.iter().any(|&z| z > 0));

        let out = canvas.render(&zones, 0.90);
        assert_eq!(out.width, demo.width);
        assert_eq!(out.height, demo.height);
        // Painted foreground pixels differ from raw greyscale undercoat, background stays identical
        let changed = out
            .argb
            .iter()
            .zip(demo.argb.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 3000, "only {changed} pixels tinted");
    }

    #[test]
    fn smart_fill_and_brush_respect_bounds_and_zones() {
        let demo = demo_unpainted_miniature();
        let mut canvas = ColorizerCanvas::from_pixel_map(&demo);
        assert!(canvas.smart_fill(demo.width / 2, demo.height / 2, 2));
        assert!(canvas.zone_mask.contains(&2));
        assert!(canvas.paint_disc(10, 10, 4, 3));
        assert_eq!(canvas.zone_mask[10 * demo.width + 10], 3);
        assert!(canvas.paint_disc(10, 10, 4, 0));
        assert_eq!(canvas.zone_mask[10 * demo.width + 10], 0);
    }

    #[test]
    fn palette_constraint_snaps_zone_color_to_real_mix() {
        let paint = Paint::new("Studio", "Crimson Lake", "#8B2232").in_system(PaintSystem::Acrylic);
        let zones = propose_scheme(&[], "Cape rouge", &[paint], true, Locale::Fr);
        assert_eq!(zones.len(), 1);
        assert!(zones[0].mix.is_some());
        assert_eq!(zones[0].color_hex, "#8B2232");
    }

    #[test]
    fn anchor_assignments_place_top_and_bottom_zones_accurately() {
        let demo = demo_unpainted_miniature();
        let mut canvas = ColorizerCanvas::from_pixel_map(&demo);
        canvas.apply_anchor_assignments(&[(1, 0.5, 0.22), (2, 0.5, 0.88)]);
        let head_pixel = canvas.zone_mask[(demo.height / 5) * demo.width + (demo.width / 2)];
        let base_pixel = canvas.zone_mask[(demo.height * 88 / 100) * demo.width + (demo.width / 2)];
        assert_eq!(head_pixel, 1);
        assert_eq!(base_pixel, 2);
    }

    #[test]
    fn two_tone_background_keeps_center_miniature_and_strips_wall_and_desk() {
        let (w, h) = (100, 120);
        let mut argb = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let in_fig = (32..=68).contains(&x) && (22..=96).contains(&y);
                let pixel = if in_fig {
                    0xFF88_8888
                } else if y < 70 {
                    // Bright wall background top
                    0xFFEE_ECE8
                } else {
                    // Dark desk surface bottom
                    0xFF28_221C
                };
                argb.push(pixel);
            }
        }
        let canvas = ColorizerCanvas::from_pixel_map(&PixelMap { width: w, height: h, argb });
        assert!(canvas.is_foreground[60 * w + 50]);
        assert!(!canvas.is_foreground[10 * w + 10]);
        assert!(!canvas.is_foreground[105 * w + 10]);
    }
}
