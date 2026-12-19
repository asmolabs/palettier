//! Native A4 PDF rendering of a [`MixingGuide`], the workbench sheet of a painting plan.
//!
//! The sheet mirrors the printable HTML version: header with the piece photo, palette, mother
//! mixes, washes, one table per zone (swatch, role, recipe) and the studio tips. Layout is done in
//! two passes: `Layout` turns the guide into positioned drawing operations split into pages,
//! then `render` draws them with krilla. Text uses the embedded DejaVu Sans fonts (accents,
//! dashes, arrows, Greek), subset into the PDF.

use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::text::{Font, TextDirection};
use palettier_domain::guide::MixingGuide;
use palettier_domain::i18n::Locale;
use skrifa::instance::{LocationRef, Size as FontSize};
use skrifa::{FontRef, MetadataProvider};
use std::collections::HashMap;

static REGULAR_TTF: &[u8] = include_bytes!("../fonts/DejaVuSans.ttf");
static BOLD_TTF: &[u8] = include_bytes!("../fonts/DejaVuSans-Bold.ttf");

// A4 portrait, in PDF points.
const PAGE_W: f32 = 595.28;
const PAGE_H: f32 = 841.89;
const MARGIN_X: f32 = 42.0;
const MARGIN_TOP: f32 = 42.0;
const MARGIN_BOTTOM: f32 = 52.0;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN_X;

const INK: u32 = 0x262320;
const TITLE_INK: u32 = 0x1F1C18;
const ACCENT: u32 = 0x7C2D12;
const MUTED: u32 = 0x57524A;
const FAINT: u32 = 0x8C8479;
const RULE: u32 = 0xEBE6DC;
const SWATCH_BORDER: u32 = 0xB8B0A4;

/// Renders `guide` as an A4 PDF. `photo` is the piece photo (JPEG, PNG or WebP bytes), if any.
pub fn guide_to_pdf(
    guide: &MixingGuide,
    photo: Option<&[u8]>,
    locale: Locale,
) -> Result<Vec<u8>, String> {
    let fonts = Fonts::load()?;
    let image = photo.and_then(decode_photo);
    let pages = Layout::new(&fonts).guide(guide, image.as_ref(), locale);
    render(&fonts, &pages, guide, image, locale)
}

/// Suggested file name for the PDF of `guide`.
pub fn pdf_file_name(guide: &MixingGuide) -> String {
    let slug = guide
        .subtitle
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .take(6)
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        "palettier-guide.pdf".to_string()
    } else {
        format!("palettier-guide-{slug}.pdf")
    }
}

fn decode_photo(bytes: &[u8]) -> Option<Image> {
    let data = || krilla::Data::from(bytes.to_vec());
    match bytes {
        [0xFF, 0xD8, ..] => Image::from_jpeg(data(), true).ok(),
        [0x89, b'P', b'N', b'G', ..] => Image::from_png(data(), true).ok(),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Image::from_webp(data(), true).ok(),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Fonts and text measurement
// ---------------------------------------------------------------------------------------------

/// One embedded face: the krilla font used to draw and its metrics used to measure.
struct Face {
    font: Font,
    metrics: FontRef<'static>,
    units_per_em: f32,
}

impl Face {
    fn load(bytes: &'static [u8]) -> Result<Self, String> {
        let font = Font::new(krilla::Data::from(bytes), 0)
            .ok_or_else(|| "police PDF illisible".to_string())?;
        let metrics = FontRef::new(bytes).map_err(|e| format!("police PDF illisible : {e}"))?;
        let units_per_em = f32::from(
            metrics
                .metrics(FontSize::unscaled(), LocationRef::default())
                .units_per_em,
        );
        Ok(Self {
            font,
            metrics,
            units_per_em,
        })
    }

    fn has_glyph(&self, c: char) -> bool {
        self.metrics.charmap().map(c).is_some()
    }

    /// Width of `text` at `size` points (advance widths, no kerning: a slight overestimate).
    fn width(&self, text: &str, size: f32, cache: &mut HashMap<char, f32>) -> f32 {
        let charmap = self.metrics.charmap();
        let glyphs = self
            .metrics
            .glyph_metrics(FontSize::unscaled(), LocationRef::default());
        text.chars()
            .map(|c| {
                *cache.entry(c).or_insert_with(|| {
                    charmap
                        .map(c)
                        .and_then(|g| glyphs.advance_width(g))
                        .unwrap_or(self.units_per_em * 0.5)
                        / self.units_per_em
                })
            })
            .sum::<f32>()
            * size
    }
}

struct Fonts {
    regular: Face,
    bold: Face,
}

impl Fonts {
    fn load() -> Result<Self, String> {
        Ok(Self {
            regular: Face::load(REGULAR_TTF)?,
            bold: Face::load(BOLD_TTF)?,
        })
    }

    fn face(&self, bold: bool) -> &Face {
        if bold { &self.bold } else { &self.regular }
    }
}

/// Replaces characters the fonts cannot draw (emoji, rare symbols) and normalizes whitespace.
fn printable(fonts: &Fonts, text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\t' | '\r' | '\u{a0}' | '\u{202f}' => ' ',
            '\n' => '\n',
            c if fonts.regular.has_glyph(c) => c,
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201c}' | '\u{201d}' => '"',
            _ => ' ',
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Layout: guide -> pages of positioned operations
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Op {
    /// Text whose baseline starts at (`x`, `y`).
    Text {
        x: f32,
        y: f32,
        size: f32,
        bold: bool,
        color: u32,
        text: String,
    },
    /// A filled (optionally outlined) rectangle.
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Option<u32>,
        stroke: Option<u32>,
    },
    /// A horizontal rule.
    Rule { x: f32, y: f32, w: f32, color: u32 },
    /// The piece photo.
    Photo { x: f32, y: f32, w: f32, h: f32 },
}

/// Styled text for one table cell.
struct Cell<'a> {
    text: &'a str,
    width: f32,
    size: f32,
    bold: bool,
    color: u32,
}

struct Layout<'f> {
    fonts: &'f Fonts,
    pages: Vec<Vec<Op>>,
    y: f32,
    widths: [HashMap<char, f32>; 2],
}

impl<'f> Layout<'f> {
    fn new(fonts: &'f Fonts) -> Self {
        Self {
            fonts,
            pages: vec![Vec::new()],
            y: MARGIN_TOP,
            widths: [HashMap::new(), HashMap::new()],
        }
    }

    fn ops(&mut self) -> &mut Vec<Op> {
        if self.pages.is_empty() {
            self.pages.push(Vec::new());
        }
        let last = self.pages.len() - 1;
        &mut self.pages[last]
    }

    fn new_page(&mut self) {
        self.pages.push(Vec::new());
        self.y = MARGIN_TOP;
    }

    /// Starts a new page unless `height` more points fit on this one.
    fn ensure(&mut self, height: f32) {
        if self.y + height > PAGE_H - MARGIN_BOTTOM && self.y > MARGIN_TOP + 1.0 {
            self.new_page();
        }
    }

    fn measure(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        let face = self.fonts.face(bold);
        face.width(text, size, &mut self.widths[usize::from(bold)])
    }

    /// Greedy word wrap into lines no wider than `width`; over-long words are split.
    fn wrap(&mut self, text: &str, width: f32, size: f32, bold: bool) -> Vec<String> {
        let text = printable(self.fonts, text);
        let space = self.measure(" ", size, bold);
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            let mut line_w = 0.0;
            for word in paragraph.split(' ').filter(|w| !w.is_empty()) {
                let mut word = word.to_string();
                let mut word_w = self.measure(&word, size, bold);
                // Split words that cannot fit on a line of their own.
                while word_w > width {
                    if !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        line_w = 0.0;
                    }
                    let mut head = String::new();
                    let mut head_w = 0.0;
                    let mut rest = word.chars().peekable();
                    while let Some(&c) = rest.peek() {
                        let cw = self.measure(&c.to_string(), size, bold);
                        if head_w + cw > width && !head.is_empty() {
                            break;
                        }
                        head.push(c);
                        head_w += cw;
                        rest.next();
                    }
                    lines.push(head);
                    word = rest.collect();
                    word_w = self.measure(&word, size, bold);
                }
                if word.is_empty() {
                    continue;
                }
                if line.is_empty() {
                    line = word;
                    line_w = word_w;
                } else if line_w + space + word_w <= width {
                    line.push(' ');
                    line.push_str(&word);
                    line_w += space + word_w;
                } else {
                    lines.push(std::mem::replace(&mut line, word));
                    line_w = word_w;
                }
            }
            if !line.is_empty() || lines.is_empty() {
                lines.push(line);
            }
        }
        if lines.len() > 1 && lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }

    fn leading(size: f32) -> f32 {
        size * 1.36
    }

    /// A wrapped paragraph spanning `width` from `x`, flowing across pages line by line.
    fn paragraph(&mut self, x: f32, width: f32, text: &str, size: f32, bold: bool, color: u32) {
        let lead = Self::leading(size);
        for line in self.wrap(text, width, size, bold) {
            self.ensure(lead);
            let baseline = self.y + size;
            self.ops().push(Op::Text {
                x,
                y: baseline,
                size,
                bold,
                color,
                text: line,
            });
            self.y += lead;
        }
    }

    fn heading(&mut self, text: &str) {
        const SIZE: f32 = 12.5;
        let lines = self.wrap(text, CONTENT_W, SIZE, true);
        // Keep the heading with at least one row of its table.
        self.ensure(14.0 + lines.len() as f32 * Self::leading(SIZE) + 30.0);
        self.y += 14.0;
        for line in lines {
            let baseline = self.y + SIZE;
            self.ops().push(Op::Text {
                x: MARGIN_X,
                y: baseline,
                size: SIZE,
                bold: true,
                color: ACCENT,
                text: line,
            });
            self.y += Self::leading(SIZE);
        }
        self.y += 4.0;
    }

    /// One table row: a swatch then text cells, separated by a bottom rule. Never split.
    fn row(&mut self, swatch: Option<&str>, cells: &[Cell<'_>]) {
        const PAD: f32 = 5.0;
        const SWATCH_W: f32 = 30.0;
        const SWATCH_H: f32 = 18.0;
        const GAP: f32 = 8.0;
        let wrapped: Vec<Vec<String>> = cells
            .iter()
            .map(|c| self.wrap(c.text, c.width, c.size, c.bold))
            .collect();
        let text_h = cells
            .iter()
            .zip(&wrapped)
            .map(|(c, lines)| lines.len() as f32 * Self::leading(c.size))
            .fold(0.0, f32::max);
        let height = text_h.max(SWATCH_H) + 2.0 * PAD;
        self.ensure(height);
        let top = self.y;
        let mut x = MARGIN_X;
        if let Some(hex) = swatch {
            let sy = top + (height - SWATCH_H) / 2.0;
            self.ops().push(Op::Rect {
                x,
                y: sy,
                w: SWATCH_W,
                h: SWATCH_H,
                fill: Some(parse_hex(hex)),
                stroke: Some(SWATCH_BORDER),
            });
            x += SWATCH_W + GAP + 2.0;
        }
        for (cell, lines) in cells.iter().zip(wrapped) {
            let lead = Self::leading(cell.size);
            let block_h = lines.len() as f32 * lead;
            let mut baseline = top + (height - block_h) / 2.0 + cell.size;
            for line in lines {
                self.ops().push(Op::Text {
                    x,
                    y: baseline,
                    size: cell.size,
                    bold: cell.bold,
                    color: cell.color,
                    text: line,
                });
                baseline += lead;
            }
            x += cell.width + GAP;
        }
        self.y = top + height;
        let y = self.y;
        self.ops().push(Op::Rule {
            x: MARGIN_X,
            y,
            w: CONTENT_W,
            color: RULE,
        });
    }

    /// Width left for the last cell of a row after a swatch and the given fixed cells.
    fn rest_width(fixed: &[f32]) -> f32 {
        CONTENT_W - 40.0 - fixed.iter().map(|w| w + 8.0).sum::<f32>()
    }

    fn header(&mut self, guide: &MixingGuide, photo: Option<&Image>) {
        let mut text_x = MARGIN_X;
        let mut photo_bottom = self.y;
        if let Some(image) = photo {
            let (iw, ih) = image.size();
            if iw > 0 && ih > 0 {
                let w = 130.0_f32;
                let h = (w * ih as f32 / iw as f32).min(170.0);
                let w = h * iw as f32 / ih as f32;
                let y = self.y;
                self.ops().push(Op::Photo {
                    x: MARGIN_X,
                    y,
                    w,
                    h,
                });
                self.ops().push(Op::Rect {
                    x: MARGIN_X,
                    y,
                    w,
                    h,
                    fill: None,
                    stroke: Some(0xD6D0C4),
                });
                text_x = MARGIN_X + w + 18.0;
                photo_bottom = y + h;
            }
        }
        let width = PAGE_W - MARGIN_X - text_x;
        self.paragraph(text_x, width, &guide.title, 20.0, true, TITLE_INK);
        self.y += 2.0;
        self.paragraph(text_x, width, &guide.subtitle, 11.0, false, MUTED);
        self.y += 4.0;
        self.paragraph(text_x, width, &guide.disclaimer, 8.5, false, 0x6E675F);
        self.y = self.y.max(photo_bottom) + 4.0;
    }

    fn guide(mut self, guide: &MixingGuide, photo: Option<&Image>, locale: Locale) -> Vec<Vec<Op>> {
        self.header(guide, photo);

        if !guide.palette_entries.is_empty() {
            self.heading(locale.tr("Ta palette", "Your Palette"));
            let behavior_w = CONTENT_W * 0.36;
            let name_w = Self::rest_width(&[34.0, behavior_w]);
            for entry in &guide.palette_entries {
                let name = if entry.paint.code.trim().is_empty() {
                    entry.paint.name.clone()
                } else {
                    format!("{} ({})", entry.paint.name, entry.paint.code)
                };
                self.row(
                    Some(&entry.paint.hex_color),
                    &[
                        Cell {
                            text: &entry.short_code,
                            width: 34.0,
                            size: 10.0,
                            bold: true,
                            color: TITLE_INK,
                        },
                        Cell {
                            text: &name,
                            width: name_w,
                            size: 10.0,
                            bold: false,
                            color: INK,
                        },
                        Cell {
                            text: &entry.behavior,
                            width: behavior_w,
                            size: 8.5,
                            bold: false,
                            color: MUTED,
                        },
                    ],
                );
            }
        }

        if !guide.mother_mixes.is_empty() {
            self.heading(locale.tr(
                "Mélanges intermédiaires à préparer en début de séance",
                "Intermediate Mother Mixes to Prepare Before Painting",
            ));
            let recipe_w = Self::rest_width(&[125.0]);
            for mm in &guide.mother_mixes {
                let label = format!("{} — {}", mm.code, mm.name);
                self.row(
                    Some(&mm.hex_color),
                    &[
                        Cell {
                            text: &label,
                            width: 125.0,
                            size: 9.5,
                            bold: true,
                            color: TITLE_INK,
                        },
                        Cell {
                            text: &mm.recipe_text,
                            width: recipe_w,
                            size: 9.5,
                            bold: false,
                            color: INK,
                        },
                    ],
                );
            }
            if !guide.mother_mixes_note.trim().is_empty() {
                self.y += 6.0;
                self.paragraph(
                    MARGIN_X,
                    CONTENT_W,
                    &guide.mother_mixes_note,
                    8.5,
                    false,
                    0x4A453E,
                );
            }
        }

        if !guide.washes.is_empty() {
            self.heading(locale.tr(
                "Lavis sur sous-couche blanche (à l'huile)",
                "Oil Washes Over White Undercoat",
            ));
            let recipe_w = Self::rest_width(&[125.0]);
            for w in &guide.washes {
                self.row(
                    Some(&w.hex_color),
                    &[
                        Cell {
                            text: &w.name,
                            width: 125.0,
                            size: 9.5,
                            bold: true,
                            color: TITLE_INK,
                        },
                        Cell {
                            text: &w.recipe_text,
                            width: recipe_w,
                            size: 9.5,
                            bold: false,
                            color: INK,
                        },
                    ],
                );
            }
            if !guide.washes_method.trim().is_empty() {
                self.y += 6.0;
                let text = format!(
                    "{} {}",
                    locale.tr("Méthode :", "Method:"),
                    guide.washes_method
                );
                self.paragraph(MARGIN_X, CONTENT_W, &text, 8.5, false, 0x4A453E);
            }
        }

        for zone in &guide.zones {
            let heading = if zone.material.trim().is_empty()
                || zone
                    .name
                    .to_lowercase()
                    .contains(&zone.material.to_lowercase())
            {
                zone.name.clone()
            } else {
                format!("{} ({})", zone.name, zone.material)
            };
            self.heading(&heading);
            let recipe_w = Self::rest_width(&[110.0]);
            for row in &zone.rows {
                self.row(
                    Some(&row.swatch_hex),
                    &[
                        Cell {
                            text: &row.role,
                            width: 110.0,
                            size: 9.5,
                            bold: true,
                            color: TITLE_INK,
                        },
                        Cell {
                            text: &row.painter_recipe,
                            width: recipe_w,
                            size: 9.0,
                            bold: false,
                            color: INK,
                        },
                    ],
                );
            }
            if !zone.note.trim().is_empty() {
                self.y += 6.0;
                self.paragraph(MARGIN_X, CONTENT_W, &zone.note, 8.5, false, 0x4A453E);
            }
        }

        if !guide.advice.is_empty() {
            self.heading(locale.tr("Conseils", "Studio Tips"));
            for (i, tip) in guide.advice.iter().enumerate() {
                let number = format!("{}.", i + 1);
                let lead = Self::leading(9.5);
                let lines = self.wrap(tip, CONTENT_W - 20.0, 9.5, false);
                self.ensure(lines.len() as f32 * lead);
                let baseline = self.y + 9.5;
                self.ops().push(Op::Text {
                    x: MARGIN_X,
                    y: baseline,
                    size: 9.5,
                    bold: true,
                    color: ACCENT,
                    text: number,
                });
                for line in lines {
                    let baseline = self.y + 9.5;
                    self.ops().push(Op::Text {
                        x: MARGIN_X + 20.0,
                        y: baseline,
                        size: 9.5,
                        bold: false,
                        color: INK,
                        text: line,
                    });
                    self.y += lead;
                }
                self.y += 3.0;
            }
        }

        if self.pages.last().is_some_and(Vec::is_empty) && self.pages.len() > 1 {
            self.pages.pop();
        }
        self.pages
    }
}

fn parse_hex(hex: &str) -> u32 {
    let digits = hex.trim().trim_start_matches('#');
    match digits.len() {
        6 => u32::from_str_radix(digits, 16).unwrap_or(0x808080),
        3 => u32::from_str_radix(digits, 16)
            .map(|v| {
                let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
                (r * 0x11) << 16 | (g * 0x11) << 8 | (b * 0x11)
            })
            .unwrap_or(0x808080),
        _ => 0x808080,
    }
}

// ---------------------------------------------------------------------------------------------
// Rendering: pages of operations -> PDF bytes
// ---------------------------------------------------------------------------------------------

fn color(rgb: u32) -> rgb::Color {
    rgb::Color::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn fill(rgb: u32) -> Fill {
    Fill {
        paint: color(rgb).into(),
        opacity: NormalizedF32::ONE,
        rule: Default::default(),
    }
}

fn render(
    fonts: &Fonts,
    pages: &[Vec<Op>],
    guide: &MixingGuide,
    photo: Option<Image>,
    locale: Locale,
) -> Result<Vec<u8>, String> {
    let mut document = Document::new();
    document.set_metadata(
        Metadata::new()
            .title(format!("{} — {}", guide.title, guide.subtitle))
            .creator("Palettier".to_string()),
    );
    let settings = PageSettings::from_wh(PAGE_W, PAGE_H)
        .ok_or_else(|| "format de page invalide".to_string())?;
    let total = pages.len();
    let footer_left = printable(fonts, &format!("{} — {}", guide.title, guide.subtitle));

    for (index, ops) in pages.iter().enumerate() {
        let mut page = document.start_page_with(settings.clone());
        let mut surface = page.surface();
        for op in ops {
            match op {
                Op::Text {
                    x,
                    y,
                    size,
                    bold,
                    color: c,
                    text,
                } => {
                    surface.set_fill(Some(fill(*c)));
                    surface.set_stroke(None);
                    surface.draw_text(
                        Point::from_xy(*x, *y),
                        fonts.face(*bold).font.clone(),
                        *size,
                        text,
                        false,
                        TextDirection::Auto,
                    );
                }
                Op::Rect {
                    x,
                    y,
                    w,
                    h,
                    fill: f,
                    stroke,
                } => {
                    let mut pb = PathBuilder::new();
                    if let Some(rect) = Rect::from_xywh(*x, *y, *w, *h) {
                        pb.push_rect(rect);
                    }
                    if let Some(path) = pb.finish() {
                        surface.set_fill(f.map(fill));
                        surface.set_stroke(stroke.map(|s| Stroke {
                            paint: color(s).into(),
                            width: 0.6,
                            ..Stroke::default()
                        }));
                        surface.draw_path(&path);
                    }
                }
                Op::Rule { x, y, w, color: c } => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(*x, *y);
                    pb.line_to(x + w, *y);
                    if let Some(path) = pb.finish() {
                        surface.set_fill(None);
                        surface.set_stroke(Some(Stroke {
                            paint: color(*c).into(),
                            width: 0.6,
                            ..Stroke::default()
                        }));
                        surface.draw_path(&path);
                    }
                }
                Op::Photo { x, y, w, h } => {
                    if let (Some(image), Some(size)) = (&photo, Size::from_wh(*w, *h)) {
                        surface.push_transform(&Transform::from_translate(*x, *y));
                        surface.draw_image(image.clone(), size);
                        surface.pop();
                    }
                }
            }
        }

        // Footer: sheet name on the left, page number on the right.
        let fy = PAGE_H - MARGIN_BOTTOM + 26.0;
        let mut pb = PathBuilder::new();
        pb.move_to(MARGIN_X, fy - 12.0);
        pb.line_to(PAGE_W - MARGIN_X, fy - 12.0);
        if let Some(path) = pb.finish() {
            surface.set_fill(None);
            surface.set_stroke(Some(Stroke {
                paint: color(RULE).into(),
                width: 0.6,
                ..Stroke::default()
            }));
            surface.draw_path(&path);
        }
        surface.set_stroke(None);
        surface.set_fill(Some(fill(FAINT)));
        let page_label = match locale {
            Locale::Fr => format!("Page {} / {total}", index + 1),
            Locale::En => format!("Page {} of {total}", index + 1),
        };
        let mut cache = HashMap::new();
        let label_w = fonts.regular.width(&page_label, 8.0, &mut cache);
        let mut left = footer_left.clone();
        while !left.is_empty()
            && fonts.regular.width(&left, 8.0, &mut cache) > CONTENT_W - label_w - 20.0
        {
            left.pop();
        }
        surface.draw_text(
            Point::from_xy(MARGIN_X, fy),
            fonts.regular.font.clone(),
            8.0,
            &left,
            false,
            TextDirection::Auto,
        );
        surface.draw_text(
            Point::from_xy(PAGE_W - MARGIN_X - label_w, fy),
            fonts.regular.font.clone(),
            8.0,
            &page_label,
            false,
            TextDirection::Auto,
        );
        surface.finish();
        page.finish();
    }

    document
        .finish()
        .map_err(|e| format!("génération du PDF impossible : {e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use palettier_domain::guide::{GuideLayerRow, GuideZone};

    fn guide(zones: usize) -> MixingGuide {
        MixingGuide {
            title: "Guide de mélanges".into(),
            subtitle: "Buste de grognard — 1/10".into(),
            disclaimer: "Dosages indicatifs.".into(),
            palette_entries: Vec::new(),
            mother_mixes: Vec::new(),
            mother_mixes_note: String::new(),
            washes: Vec::new(),
            washes_method: String::new(),
            zones: (0..zones)
                .map(|i| GuideZone {
                    name: format!("Épaulettes {i}"),
                    material: "Laine écarlate".into(),
                    note: "Ombres froides → lumières chaudes ; ΔE < 3.".into(),
                    rows: ["Base", "Ombre 2", "Ombre 1", "Lumière 1", "Lumière 2"]
                        .iter()
                        .map(|role| GuideLayerRow {
                            role: (*role).into(),
                            swatch_hex: "#C0392B".into(),
                            target_hex: "#C0392B".into(),
                            painter_recipe:
                                "2 Ga + Rc (Technique proposée : couche bien couvrante \
                                             posée uniformément sur la zone claire préparée) 🎨"
                                    .into(),
                            placement_note: String::new(),
                            delta_e: 1.2,
                        })
                        .collect(),
                })
                .collect(),
            advice: vec!["Travaillez du sombre vers le clair.".into()],
        }
    }

    #[test]
    fn a_guide_renders_to_a_pdf() {
        let pdf = guide_to_pdf(&guide(2), None, Locale::Fr).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        // Fonts are subset: the file stays far smaller than the embedded TTFs.
        assert!(pdf.len() < 200_000, "{} bytes", pdf.len());
    }

    #[test]
    fn long_guides_flow_onto_several_pages() {
        let fonts = Fonts::load().unwrap();
        let one = Layout::new(&fonts).guide(&guide(1), None, Locale::Fr);
        let many = Layout::new(&fonts).guide(&guide(12), None, Locale::Fr);
        assert_eq!(one.len(), 1);
        assert!(many.len() > 2, "{} pages", many.len());
        for page in &many {
            for op in page {
                if let Op::Text { y, .. } = op {
                    assert!(
                        *y <= PAGE_H - MARGIN_BOTTOM + 1.0,
                        "text below the margin at {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn text_wraps_within_its_column_and_unknown_glyphs_are_dropped() {
        let fonts = Fonts::load().unwrap();
        let mut layout = Layout::new(&fonts);
        let text = "Montée lumineuse chaude orangée fondue au corps du rouge 🎨 supercalifragilisticexpialidocious";
        let lines = layout.wrap(text, 90.0, 9.0, false);
        assert!(lines.len() > 3);
        for line in &lines {
            assert!(layout.measure(line, 9.0, false) <= 90.0 + 0.01, "{line}");
            assert!(!line.contains('🎨'));
        }
    }

    /// `PALETTIER_PDF_SAMPLE=<photo.jpg> cargo test -p palettier-pdf -- --ignored` writes
    /// `sample.pdf` next to the photo, for a visual check.
    #[test]
    #[ignore = "writes a sample PDF for visual inspection"]
    fn write_a_sample_pdf() {
        let Ok(photo_path) = std::env::var("PALETTIER_PDF_SAMPLE") else {
            return;
        };
        let photo = std::fs::read(&photo_path).unwrap();
        let pdf = guide_to_pdf(&guide(6), Some(&photo), Locale::Fr).unwrap();
        let out = std::path::Path::new(&photo_path).with_file_name("sample.pdf");
        std::fs::write(out, pdf).unwrap();
    }

    #[test]
    fn hex_colors_are_parsed_leniently() {
        assert_eq!(parse_hex("#C0392B"), 0xC0392B);
        assert_eq!(parse_hex("fa0"), 0xFFAA00);
        assert_eq!(parse_hex("oops"), 0x808080);
    }

    #[test]
    fn the_file_name_comes_from_the_subtitle() {
        assert_eq!(
            pdf_file_name(&guide(0)),
            "palettier-guide-buste-de-grognard-1-10.pdf"
        );
    }
}
