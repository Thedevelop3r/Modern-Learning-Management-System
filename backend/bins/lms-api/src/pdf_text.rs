//! Mixed-script PDF text for `report_cards.rs`'s Arabic and Urdu documents:
//! Arabic-script runs shaped for real (joined letterforms and ligatures via
//! `rustybuzz`'s OpenType GSUB, not the disconnected isolated-form glyphs a
//! naive character-by-character render would produce) against an embedded
//! Noto Naskh Arabic font, interleaved with Latin/numeric runs rendered
//! through `printpdf`'s existing builtin-font path.
//!
//! Both Arabic and Urdu are written in Perso-Arabic script sharing the same
//! Unicode ranges (Urdu adds only a handful of extra letters already inside
//! those ranges), so one embedded font and one shaping pipeline covers both
//! — matching Noto Naskh Arabic's own `fontconfig` language coverage, which
//! explicitly lists `ur` alongside `ar`.
//!
//! ## What this deliberately does not attempt
//!
//! A template string is split into runs by *script*, not by the full
//! Unicode Bidirectional Algorithm (UAX #9): each run is classified as
//! Arabic-script or not by its characters alone, and the run *sequence* is
//! reversed for right-to-left display. This is the exact behaviour UAX #9's
//! own rule L2 produces for the shapes of text this module actually
//! renders — a single right-to-left paragraph with plain (non-nested,
//! non-explicitly-embedded) Arabic and Latin/numeric runs side by side, the
//! only shape every fixed template string here (`pdf_labels.rs`) plus
//! interpolated student/course data ever takes. It is not a general bidi
//! implementation: paired punctuation (parentheses, brackets) is not
//! mirrored per UAX #9 rule L4, so template strings are written to avoid
//! them in mixed runs (see `pdf_labels.rs`'s own doc comment).
//!
//! Lines are right-margin anchored, as right-to-left text conventionally
//! is. That needs
//! the *exact* rendered width of every run, including the standard-14
//! fonts' own metrics — printpdf's own `ParsedFont` type (what every
//! external, embedded font already goes through) turned out to expose
//! exactly that for a `BuiltinFont` too, via `BuiltinFont::
//! get_parsed_font()`, `ParsedFont::lookup_glyph_index` and
//! `ParsedFont::get_glyph_width`: the same bundled subset-font bytes
//! printpdf itself embeds when a `BuiltinFont` is used, so a width measured
//! here always matches what's actually drawn. See `rtl_line_width_pt` and
//! `report_cards.rs`'s own `label_line`, which uses it to compute each
//! line's left edge from the page's fixed right margin instead of a fixed
//! left one. Left-to-right glyph placement *within* a shaped run relies
//! entirely on each glyph's own width already embedded in the font's
//! `hmtx` table (every `Codepoint`'s `offset` is `0.0`) rather than
//! rustybuzz's own positioning output — correct for plain text in this
//! font, since nothing rendered here carries the combining diacritics
//! whose `GPOS` mark-attachment offsets that would actually need.
//!
//! ## A real `printpdf` 0.12.8 bug this module works around
//!
//! `Op::SetTextCursor` is documented as an *absolute* jump, but its
//! serializer (`serialize.rs`) writes the raw position straight out as a
//! PDF `Td` operator's operands — and `Td` itself is defined by the PDF
//! spec as *relative to the current text line's start*, not absolute. So
//! every `SetTextCursor` after the first one inside a `BT`/`ET` text
//! section lands at the SUM of every position emitted so far, not the
//! position asked for — drifting off the page within two or three lines
//! and leaving everything after the first line invisible, confirmed by
//! dumping a rendered PDF's raw content stream (`pikepdf`) and walking the
//! accumulating `Td` operands by hand. This isn't specific to Arabic text
//! or external fonts (a plain-English multi-line `BuiltinFont` document
//! hits it too); this module and `report_cards.rs`'s own `PageBuilder`
//! both position every line with `Op::SetTextMatrix { matrix:
//! TextMatrix::Translate(x, y) }` instead, which serializes to PDF's `Tm`
//! operator — genuinely absolute, unconditionally, by spec.

use printpdf::{
    BuiltinFont, Codepoint, Color, FontId, Op, ParsedFont, PdfDocument, PdfFontHandle, Point, Pt,
    TextItem, TextMatrix,
};

/// Builtin-font metrics for *measuring* (not embedding -- `report_cards.rs`
/// still embeds `BuiltinFont` text through printpdf's own normal
/// `PdfFontHandle::Builtin` path) the Latin/numeric runs inside an RTL
/// line, so the whole line's width is known before it's drawn. Loaded from
/// `BuiltinFont::get_parsed_font()`, the exact bundled font bytes printpdf
/// itself uses to show `BuiltinFont` text, so a measured width always
/// matches what's actually drawn rather than some other Helvetica's own
/// numbers.
struct LatinMetrics {
    regular: ParsedFont,
    bold: ParsedFont,
}

impl LatinMetrics {
    fn load() -> Self {
        let regular = BuiltinFont::Helvetica
            .get_parsed_font()
            .expect("printpdf's bundled Helvetica font must parse");
        let bold = BuiltinFont::HelveticaBold
            .get_parsed_font()
            .expect("printpdf's bundled Helvetica-Bold font must parse");
        Self { regular, bold }
    }

    /// Total advance width of `text` in font units, plus that font's own
    /// units-per-em to scale by. A character with no glyph in this font
    /// contributes zero rather than panicking -- none are expected, since
    /// `pdf_labels.rs`'s narrative text and interpolated student/course
    /// data are plain WinAnsi Latin, digits and punctuation, the exact set
    /// `BuiltinFont::Helvetica`'s own bundled subset covers.
    fn width_units(&self, bold: bool, text: &str) -> (i64, u16) {
        let font = if bold { &self.bold } else { &self.regular };
        let units: i64 = text
            .chars()
            .map(|c| {
                font.lookup_glyph_index(c as u32)
                    .and_then(|gid| font.get_glyph_width(gid))
                    .unwrap_or(0) as i64
            })
            .sum();
        (units, font.units_per_em)
    }
}

const ARABIC_REGULAR_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/NotoNaskhArabic-Regular.ttf");
const ARABIC_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/NotoNaskhArabic-Bold.ttf");
const BENGALI_REGULAR_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSansBengali-Regular.ttf");
const BENGALI_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/NotoSansBengali-Bold.ttf");
const DEVANAGARI_REGULAR_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSansDevanagari-Regular.ttf");
const DEVANAGARI_BOLD_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSansDevanagari-Bold.ttf");

/// Non-Latin scripts that require embedded Noto fonts and OpenType shaping via
/// `rustybuzz`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShapedScript {
    Arabic,
    Bengali,
    Devanagari,
}

impl ShapedScript {
    pub(crate) fn is_rtl(self) -> bool {
        matches!(self, Self::Arabic)
    }

    fn rustybuzz_script(self) -> rustybuzz::Script {
        match self {
            Self::Arabic => rustybuzz::script::ARABIC,
            Self::Bengali => rustybuzz::script::BENGALI,
            Self::Devanagari => rustybuzz::script::DEVANAGARI,
        }
    }

    fn direction(self) -> rustybuzz::Direction {
        if self.is_rtl() {
            rustybuzz::Direction::RightToLeft
        } else {
            rustybuzz::Direction::LeftToRight
        }
    }

    fn matches_char(self, c: char) -> bool {
        match self {
            Self::Arabic => is_arabic_script(c),
            Self::Bengali => matches!(c as u32, 0x0980..=0x09FF),
            Self::Devanagari => matches!(c as u32, 0x0900..=0x097F),
        }
    }

    fn font_bytes(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Arabic => (ARABIC_REGULAR_BYTES, ARABIC_BOLD_BYTES),
            Self::Bengali => (BENGALI_REGULAR_BYTES, BENGALI_BOLD_BYTES),
            Self::Devanagari => (DEVANAGARI_REGULAR_BYTES, DEVANAGARI_BOLD_BYTES),
        }
    }
}

/// One weight of an embedded Noto font: parsed twice, for two different
/// jobs that need the same bytes — `parsed` for `printpdf`'s own PDF
/// embedding/subsetting, `face` for `rustybuzz`'s shaping.
pub(crate) struct ArabicFace {
    parsed: ParsedFont,
    face: rustybuzz::Face<'static>,
}

impl ArabicFace {
    fn load(bytes: &'static [u8]) -> Self {
        let mut warnings = Vec::new();
        let parsed = ParsedFont::from_bytes(bytes, 0, &mut warnings)
            .expect("bundled Noto font must parse (see assets/fonts/README.md)");
        let face = rustybuzz::Face::from_slice(bytes, 0)
            .expect("bundled Noto font must parse for shaping");
        Self { parsed, face }
    }
}

/// Both weights of an embedded script font, loaded and registered with a
/// document in one step, so `shaped_line_ops` only ever needs one reference
/// (keeping its own argument count within `clippy::too_many_arguments`)
/// instead of the font data and its document-specific ids separately.
pub(crate) struct ArabicFonts {
    script: ShapedScript,
    regular: ArabicFace,
    bold: ArabicFace,
    regular_id: FontId,
    bold_id: FontId,
    latin: LatinMetrics,
}

impl ArabicFonts {
    pub(crate) fn load(doc: &mut PdfDocument) -> Self {
        Self::load_script(doc, ShapedScript::Arabic)
    }

    pub(crate) fn load_script(doc: &mut PdfDocument, script: ShapedScript) -> Self {
        let (reg_bytes, bold_bytes) = script.font_bytes();
        let regular = ArabicFace::load(reg_bytes);
        let bold = ArabicFace::load(bold_bytes);
        let regular_id = doc.add_font(&regular.parsed);
        let bold_id = doc.add_font(&bold.parsed);
        Self {
            script,
            regular,
            bold,
            regular_id,
            bold_id,
            latin: LatinMetrics::load(),
        }
    }

    pub(crate) fn is_rtl(&self) -> bool {
        self.script.is_rtl()
    }
}

fn is_arabic_script(c: char) -> bool {
    matches!(c as u32,
        0x0600..=0x06FF   // Arabic
        | 0x0750..=0x077F // Arabic Supplement
        | 0x08A0..=0x08FF // Arabic Extended-A
        | 0xFB50..=0xFDFF // Arabic Presentation Forms-A
        | 0xFE70..=0xFEFF // Arabic Presentation Forms-B
    )
}

/// Splits `text` into maximal runs of Arabic-script vs. everything else, in
/// logical (reading, not visual) order. A run boundary opens on a genuinely
/// Arabic-script character, a Latin letter, an ASCII digit, or an em dash;
/// plain spaces and simple attached punctuation (like a label's trailing
/// colon) stay with whichever run they're already inside, so
/// `"الطالب: "` doesn't split before `"Ali Raza"`.
///
/// Digits and the em dash are decisive — never left as attachable neutrals
/// — for two reasons a lone attached digit like `"الفصل 3"`'s doesn't run
/// into: the embedded Noto Naskh Arabic font has no glyph for an em dash or
/// an ASCII hyphen at all (confirmed against its own `cmap`), so either
/// lands as a missing-glyph box if shaped as Arabic; and `shape_arabic_run`
/// always shapes right-to-left, which is a no-op for a single digit but
/// visibly reverses a multi-digit run like a date (`"2026-09-22"` shaped
/// as Arabic comes out `"22-90-6202"`) — this module doesn't run full
/// Unicode bidi resolution (see its own doc comment), so the only way to
/// keep a numeric run in its actual left-to-right order is to never hand
/// it to the Arabic shaper at all.
fn script_runs_for(script: ShapedScript, text: &str) -> Vec<(bool, &str)> {
    let mut runs = Vec::new();
    let mut current: Option<bool> = None;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        let decisive = if script.matches_char(c) {
            Some(true)
        } else if c.is_ascii_alphanumeric() || c == '—' {
            Some(false)
        } else {
            None
        };
        if let Some(is_shaped) = decisive
            && current.is_some_and(|cur| cur != is_shaped)
        {
            runs.push((current.expect("checked above"), &text[start..i]));
            start = i;
            current = Some(is_shaped);
        } else if decisive.is_some() && current.is_none() {
            current = decisive;
        }
    }
    runs.push((current.unwrap_or(false), &text[start..]));
    runs
}

#[cfg(test)]
fn script_runs(text: &str) -> Vec<(bool, &str)> {
    script_runs_for(ShapedScript::Arabic, text)
}

/// Shapes one script run against `face` via OpenType GSUB using the script's
/// native direction, setting each glyph's `cid` to its first source character
/// so the PDF's ToUnicode map still round-trips for copy-paste.
fn shape_script_run(face: &rustybuzz::Face, script: ShapedScript, text: &str) -> Vec<Codepoint> {
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.set_direction(script.direction());
    buffer.set_script(script.rustybuzz_script());
    let shaped = rustybuzz::shape(face, &[], buffer);
    shaped
        .glyph_infos()
        .iter()
        .map(|info| {
            let cid = text[info.cluster as usize..]
                .chars()
                .next()
                .map(String::from);
            Codepoint {
                gid: info.glyph_id as u16,
                offset: 0.0,
                cid,
            }
        })
        .collect()
}

/// Total advance width of one shaped run, in font units.
fn shaped_run_advance_units(face: &rustybuzz::Face, script: ShapedScript, text: &str) -> i32 {
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.set_direction(script.direction());
    buffer.set_script(script.rustybuzz_script());
    let shaped = rustybuzz::shape(face, &[], buffer);
    shaped.glyph_positions().iter().map(|p| p.x_advance).sum()
}

/// The total rendered width of `text`, in points, exactly as `rtl_line_ops`
/// would draw it at `size_pt`.
pub(crate) fn rtl_line_width_pt(arabic: &ArabicFonts, bold: bool, size_pt: f32, text: &str) -> f32 {
    let face = if bold {
        &arabic.bold.face
    } else {
        &arabic.regular.face
    };
    script_runs_for(arabic.script, text)
        .into_iter()
        .map(|(is_shaped, run_text)| {
            if run_text.is_empty() {
                0.0
            } else if is_shaped {
                let units = shaped_run_advance_units(face, arabic.script, run_text);
                units as f32 / face.units_per_em() as f32 * size_pt
            } else {
                let (units, units_per_em) = arabic.latin.width_units(bold, run_text);
                units as f32 / f32::from(units_per_em) * size_pt
            }
        })
        .sum()
}

/// The `Op`s to show one line of possibly-mixed-script shaped text at `pos`.
/// RTL scripts reverse the run order for visual left-to-right display; LTR
/// Indic scripts keep logical order.
pub(crate) fn rtl_line_ops(
    pos: Point,
    arabic: &ArabicFonts,
    bold: bool,
    latin_font: BuiltinFont,
    size_pt: f32,
    color: Color,
    text: &str,
) -> Vec<Op> {
    let mut ops = vec![
        Op::SetFillColor { col: color },
        Op::SetTextMatrix {
            matrix: TextMatrix::Translate(pos.x, pos.y),
        },
    ];
    let (face, font_id) = if bold {
        (&arabic.bold.face, &arabic.bold_id)
    } else {
        (&arabic.regular.face, &arabic.regular_id)
    };
    let mut runs = script_runs_for(arabic.script, text);
    if arabic.script.is_rtl() {
        runs.reverse();
    }
    for (is_shaped, run_text) in runs {
        if run_text.is_empty() {
            continue;
        }
        if is_shaped {
            ops.push(Op::SetFont {
                font: PdfFontHandle::External(font_id.clone()),
                size: Pt(size_pt),
            });
            ops.push(Op::ShowText {
                items: vec![TextItem::GlyphIds(shape_script_run(
                    face,
                    arabic.script,
                    run_text,
                ))],
            });
        } else {
            ops.push(Op::SetFont {
                font: PdfFontHandle::Builtin(latin_font),
                size: Pt(size_pt),
            });
            ops.push(Op::ShowText {
                items: vec![TextItem::Text(run_text.to_owned())],
            });
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_runs_keep_attached_punctuation_with_their_neighbour() {
        assert_eq!(script_runs("hello"), vec![(false, "hello")]);
        assert_eq!(script_runs("مرحبا"), vec![(true, "مرحبا")]);
        // A trailing colon and space inside an Arabic label stay attached,
        // not split into their own run.
        assert_eq!(
            script_runs("الطالب: Ali Raza"),
            vec![(true, "الطالب: "), (false, "Ali Raza")],
        );
        assert_eq!(
            script_runs("Grade: ب"),
            vec![(false, "Grade: "), (true, "ب")],
        );
    }

    #[test]
    fn script_runs_split_a_digit_out_of_an_arabic_phrase() {
        // Unlike attached punctuation, a digit always opens a new run --
        // seeing this in isolation, a single digit like this looks like it
        // could just as well stay merged with the Arabic run before it
        // (reversing one character is a no-op); this module's own doc
        // comment on `script_runs` explains why it can't special-case that:
        // the same rule has to also handle a full multi-digit run (a date,
        // an ID) without reversing it, so digits never merge, period.
        assert_eq!(script_runs("الفصل 3"), vec![(true, "الفصل "), (false, "3")],);
    }

    #[test]
    fn script_runs_split_an_em_dash_out_of_an_arabic_phrase() {
        // The embedded Arabic font has no em-dash glyph at all -- merging
        // it into an Arabic run renders a missing-glyph box.
        assert_eq!(
            script_runs("بطاقة — Fall"),
            vec![(true, "بطاقة "), (false, "— Fall")],
        );
    }

    #[test]
    fn script_runs_keep_a_multi_digit_run_in_reading_order() {
        // The regression case for the digit-reversal bug this module's own
        // doc comment describes: a whole date/timestamp trailing an Arabic
        // label must land in ONE non-Arabic run, in its original order --
        // not merged into the Arabic run and shaped right-to-left, which
        // would reverse "2026-09-22" into "22-90-6202".
        assert_eq!(
            script_runs("بتاريخ 2026-09-22T00:00:00Z"),
            vec![(true, "بتاريخ "), (false, "2026-09-22T00:00:00Z")],
        );
    }

    #[test]
    fn script_runs_handle_empty_and_pure_neutral_text() {
        assert_eq!(script_runs(""), vec![(false, "")]);
    }

    #[test]
    fn arabic_shaping_joins_letters_into_contextual_forms() {
        let mut doc = PdfDocument::new("test");
        let fonts = ArabicFonts::load(&mut doc);
        // بركة ("blessing"): four letters that, joined in a real word, each
        // take a different *contextual* glyph than the same letter shaped
        // completely alone (its isolated form) -- Arabic's medial/final/
        // initial joining forms only appear when GSUB actually sees
        // neighbouring letters. Comparing the whole word's shaped glyph ids
        // against each letter's own isolated-form id proves real OpenType
        // joining ran, not just a character-by-character cmap lookup (which
        // would produce the *same* glyph ids either way).
        let word = "بركة";
        let word_glyphs = shape_script_run(&fonts.regular.face, ShapedScript::Arabic, word);
        assert_eq!(word_glyphs.len(), word.chars().count());
        assert!(
            word_glyphs.iter().all(|g| g.gid != 0),
            "every glyph must be a real, mapped glyph, not .notdef: {word_glyphs:?}",
        );
        let isolated_glyphs: Vec<u16> = word
            .chars()
            .map(|c| {
                let g = shape_script_run(&fonts.regular.face, ShapedScript::Arabic, &c.to_string());
                assert_eq!(g.len(), 1, "a single character must shape to one glyph");
                g[0].gid
            })
            .collect();
        assert_ne!(
            word_glyphs.iter().map(|g| g.gid).collect::<Vec<_>>(),
            isolated_glyphs,
            "shaping the whole word produced the same glyphs as shaping each \
             letter alone, meaning no contextual joining actually happened",
        );
    }

    #[test]
    fn rtl_line_ops_positions_with_an_absolute_text_matrix_not_a_cursor() {
        // The regression test for the printpdf Td-accumulation bug this
        // module's own doc comment describes: every line MUST position
        // itself with `Op::SetTextMatrix` (an absolute `Tm`), never
        // `Op::SetTextCursor` (a `Td` that printpdf's serializer emits as
        // absolute-looking numbers but the PDF spec defines as relative to
        // the running text line, so a second use drifts off the page).
        let mut doc = PdfDocument::new("test");
        let fonts = ArabicFonts::load(&mut doc);
        let black = Color::Rgb(printpdf::Rgb {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            icc_profile: None,
        });
        let ops = rtl_line_ops(
            Point::new(printpdf::Mm(20.0), printpdf::Mm(270.0)),
            &fonts,
            false,
            BuiltinFont::Helvetica,
            20.0,
            black,
            "مرحبا",
        );
        assert!(
            ops.iter().any(|op| matches!(op, Op::SetTextMatrix { .. })),
            "expected an absolute Tm-based position: {ops:?}",
        );
        assert!(
            !ops.iter().any(|op| matches!(op, Op::SetTextCursor { .. })),
            "Op::SetTextCursor's Td serializes as relative and drifts off \
             the page on any line after the first: {ops:?}",
        );
    }

    #[test]
    fn rtl_line_width_grows_with_more_text_and_with_size() {
        let mut doc = PdfDocument::new("test");
        let fonts = ArabicFonts::load(&mut doc);
        let short = rtl_line_width_pt(&fonts, false, 12.0, "مرحبا");
        let long = rtl_line_width_pt(&fonts, false, 12.0, "مرحبا بكم جميعا");
        assert!(short > 0.0, "{short}");
        assert!(
            long > short,
            "a longer phrase must measure wider: {short} vs {long}"
        );

        let bigger_size = rtl_line_width_pt(&fonts, false, 24.0, "مرحبا");
        assert!(
            (bigger_size - short * 2.0).abs() < 0.01,
            "width must scale linearly with size: {short} at 12pt, {bigger_size} at 24pt",
        );
    }

    #[test]
    fn rtl_line_width_measures_mixed_script_lines_too() {
        // A line that's entirely Latin (no Arabic-script run at all) must
        // still measure a sensible, nonzero width through the same
        // function -- the Latin-only branch of `rtl_line_width_pt` isn't
        // just reachable through a mixed line.
        let mut doc = PdfDocument::new("test");
        let fonts = ArabicFonts::load(&mut doc);
        let latin_only = rtl_line_width_pt(&fonts, false, 12.0, "Fall 2026");
        assert!(latin_only > 0.0, "{latin_only}");

        // A mixed line's width is between its Arabic-only and Latin-only
        // parts combined -- not zero, and not wildly disproportionate to
        // either substring measured alone.
        let mixed = rtl_line_width_pt(&fonts, false, 12.0, "بطاقة — Fall");
        let arabic_part = rtl_line_width_pt(&fonts, false, 12.0, "بطاقة ");
        let latin_part = rtl_line_width_pt(&fonts, false, 12.0, "— Fall");
        assert!(
            (mixed - (arabic_part + latin_part)).abs() < 0.01,
            "a mixed line's width must be its runs' widths summed: {mixed} vs {arabic_part} + {latin_part}",
        );
    }

    #[test]
    fn rtl_line_width_distinguishes_bold_from_regular() {
        let mut doc = PdfDocument::new("test");
        let fonts = ArabicFonts::load(&mut doc);
        let regular = rtl_line_width_pt(&fonts, false, 12.0, "Fall 2026");
        let bold = rtl_line_width_pt(&fonts, true, 12.0, "Fall 2026");
        assert_ne!(
            regular, bold,
            "bold Helvetica's glyphs are wider than regular's, so measuring \
             the same text against the wrong weight must not coincidentally \
             agree",
        );
    }
}
