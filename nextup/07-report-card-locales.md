<div align="center">

# 07 · More report card and transcript languages

![area](https://img.shields.io/badge/area-lms--api-6366F1) ![size](https://img.shields.io/badge/size-S%E2%80%93M-22C55E) ![needs](https://img.shields.io/badge/needs-fonts-64748B)

</div>

## Why

Report cards, transcripts and certificates render as PDFs in the
organisation's locale. Today that means English, Arabic and Urdu (with
right-to-left layout and Nastaliq shaping). Schools that teach in other
languages get English.

## What exists today

| Piece | Where |
|---|---|
| The locale enum and every translated label | `backend/bins/lms-api/src/pdf_labels.rs` (`DocumentLocale::{En, Ar, Ur}`, `DocumentLocale::parse`, `is_rtl`) |
| Text shaping and bidi for the PDF | `backend/bins/lms-api/src/pdf_text.rs` (rustybuzz) |
| The documents | `report_cards.rs`, `certificates.rs` |
| PDF writer | `printpdf` (staying, by decision) |
| Fonts | bundled with the crate. Check `pdf_text.rs` for how each locale picks its font |

## Plan

### 1. Pick languages with real demand

Ask in the issue which languages schools need. Good candidates: **Persian**
and **Pashto** (both RTL, Arabic script, so they reuse the shaping path),
**Bengali** and **Hindi** (complex Indic shaping), **French** and **Turkish**
(Latin, the easy case).

### 2. Add one locale end to end

Use the Latin case first, to learn the shape of the change:

1. Add the variant to `DocumentLocale`, and its code to `parse()`.
2. Add a match arm to **every** label function in `pdf_labels.rs`. The
   compiler lists every one you've missed, because the matches are
   exhaustive. Keep that: never add a `_ =>` catch-all.
3. If the script needs a font that isn't bundled, add a **Noto** font (they
   have an open licence) under the same folder as the existing ones, and
   wire it into font selection in `pdf_text.rs`. Subset it if it's large.
4. For a new RTL locale, return `true` from `is_rtl()`, and check that
   numbers and Latin names inside RTL text keep their order (the existing
   Arabic tests show how).

### 3. Make it selectable

Check where the organisation's locale is set (the organisation profile in
`lms-api/src/organization.rs`, and its settings page under
`web/src/app/organization/settings`). Add the new codes there and to any
validation list.

### 4. Get translations reviewed

A native speaker must review the labels. Put their sign-off in the PR. A
machine-translated report card is worse than an English one.

## Tests

- [ ] Unit (in `pdf_labels.rs`): every label for the new locale is non-empty and differs from English
- [ ] Unit (in `pdf_text.rs`): shaping a sample sentence produces glyphs, with no `.notdef` boxes, from the chosen font
- [ ] Integration (`tests/it/report_cards.rs`): an organisation in the new locale downloads a report card; the PDF is valid and contains the translated title
- [ ] Manual: open the PDF in two different viewers and check the text renders and copies correctly

## Done when

- [ ] At least one new locale ships with reviewed translations
- [ ] Adding a further locale is documented in a comment at the top of `pdf_labels.rs`
- [ ] The organisation settings page offers it
- [ ] fmt, clippy and the full test suite pass
