//! Report cards and transcripts (PLAN.md §6, the last piece):
//! a PDF rendering of a student's already-*published* `course_results`,
//! carrying a verification code (printed and as a QR code) that a third
//! party can check via `GET /v1/verify/{token}` without needing the
//! original file or the student's login.
//!
//! Rendered in the organisation's own locale (PLAN.md's "rendered in the
//! recipient's locale" requirement): English uses `printpdf`'s bundled
//! standard-14 fonts as before; Arabic and Urdu are shaped for real against
//! an embedded font (`pdf_text.rs`), with their fixed template text
//! translated (`pdf_labels.rs`) — see both modules' own doc comments for
//! exactly what that does and doesn't cover (the course table itself stays
//! English/Latin monospace in every locale).
//!
//! Generation stays synchronous, on demand, even though `bins/workers` now
//! exists: report card PDFs could be a queued job, but (see
//! `student_import.rs`'s module doc comment for the fuller reasoning that
//! applies here too) found no real benefit to queuing a single-page,
//! sub-second render that a student is actively waiting on — unlike a
//! multi-hundred-row CSV import, there's no batch of independent work to
//! move off the request, and unlike video transcoding there's no
//! long-running external process to keep off the request thread. Queuing
//! it would only add polling latency to what's currently an instant
//! download, for a job kind that would still need `report_card_pdf`'s own
//! `Access`-scoped permission check and `credentials::sign_in_url` call --
//! the same "business logic lives inside `lms-api`'s own binary crate"
//! boundary `student_import.rs` hit, without even queuing's usual payoff
//! here.
//!
//! Each download is a fresh render with its own verification row: the
//! underlying numbers never change once published (`calculation.rs`'s own
//! versioning guarantee), but nothing needs the literal PDF bytes to stay
//! stable, so there's no object storage involved — the document is
//! regenerated from `course_results` every time, the same way `/v1/me/gpa`
//! computes live rather than reading a cached summary.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use printpdf::{
    BuiltinFont, Color, LinePoint, Mm, Op, PaintMode, PdfDocument, PdfFontHandle, PdfPage,
    PdfSaveOptions, Point, Polygon, PolygonRing, Pt, Rgb, TextItem, TextMatrix, WindingOrder,
};
use qrcode::QrCode;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::calculation::{GpaSummary, TermGpa, compute_gpa};
use crate::credentials;
use crate::pdf_labels::{self, DocumentLocale};
use crate::pdf_text;
use crate::students::{
    Student, can_view as student_can_view, fetch_student, guardian_can_view, student_resource,
};
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(my_report_card))
        .routes(routes!(student_report_card))
        .routes(routes!(my_transcript))
        .routes(routes!(student_transcript))
        .routes(routes!(guardian_student_report_card))
        .routes(routes!(guardian_student_transcript))
        .routes(routes!(verify))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn pdf_error(context: &str, err: impl std::fmt::Display) -> ApiError {
    ApiError::Internal(anyhow::anyhow!("{context}: {err}"))
}

#[derive(sqlx::FromRow)]
struct CourseRow {
    term_id: Uuid,
    term_name: String,
    course_code: String,
    course_title: String,
    credit_hours: f64,
    percent: f64,
    band_label: Option<String>,
    grade_points: f64,
}

/// Every published course result for the student, optionally narrowed to
/// one term (`report_card`) or across all of them (`transcript`).
async fn fetch_course_rows(
    conn: &mut PgConnection,
    student_user_id: Uuid,
    term_id: Option<Uuid>,
) -> Result<Vec<CourseRow>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT cr.term_id, t.name AS term_name, c.code AS course_code, \
         c.title AS course_title, cr.credit_hours::float8 AS credit_hours, \
         cr.percent::float8 AS percent, cr.band_label, \
         cr.grade_points::float8 AS grade_points \
         FROM course_results cr \
         JOIN courses c ON c.id = cr.course_id \
         JOIN terms t ON t.id = cr.term_id \
         WHERE cr.student_user_id = $1 AND ($2::uuid IS NULL OR cr.term_id = $2) \
         ORDER BY t.starts_on, c.code",
    )
    .bind(student_user_id)
    .bind(term_id)
    .fetch_all(&mut *conn)
    .await?)
}

/// Inserts a fresh verification row and returns its plaintext token (given
/// to the caller once, only the SHA-256 hash is stored) and its `issued_at`.
async fn issue_verification(
    conn: &mut PgConnection,
    student_user_id: Uuid,
    kind: &str,
    term_id: Option<Uuid>,
    issued_by: Uuid,
) -> Result<(String, String), ApiError> {
    let bytes: [u8; 32] = rand::random();
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let hash = Sha256::digest(token.as_bytes()).to_vec();
    let issued_at: String = sqlx::query_scalar(
        "INSERT INTO report_card_verifications \
         (id, token_hash, student_user_id, kind, term_id, issued_by) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         RETURNING to_json(issued_at) #>> '{}'",
    )
    .bind(new_id())
    .bind(&hash)
    .bind(student_user_id)
    .bind(kind)
    .bind(term_id)
    .bind(issued_by)
    .fetch_one(&mut *conn)
    .await?;
    Ok((token, issued_at))
}

fn format_points(value: f64) -> String {
    if value == value.round() {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

/// Renders `data` as vector filled-rectangle `printpdf` operations inside a
/// square of `size_mm` x `size_mm` whose bottom-left corner is `(x_mm, y_mm)`,
/// including a 2-module quiet zone on each side.
pub(crate) fn qr_code_ops(
    data: &str,
    x_mm: f32,
    y_mm: f32,
    size_mm: f32,
) -> Result<Vec<Op>, ApiError> {
    let code = QrCode::new(data.as_bytes())
        .map_err(|err| pdf_error("building the verification QR code", err))?;
    let width = code.width();
    let quiet = 2usize;
    let total_modules = (width + quiet * 2) as f32;
    let module_mm = size_mm / total_modules;

    let mut rings = Vec::new();
    for row in 0..width {
        for col in 0..width {
            if code[(col, row)] == qrcode::Color::Dark {
                let x0 = x_mm + (col + quiet) as f32 * module_mm;
                let x1 = x0 + module_mm;
                let y1 = y_mm + size_mm - (row + quiet) as f32 * module_mm;
                let y0 = y1 - module_mm;
                rings.push(PolygonRing {
                    points: vec![
                        LinePoint {
                            p: Point::new(Mm(x0), Mm(y0)),
                            bezier: false,
                        },
                        LinePoint {
                            p: Point::new(Mm(x1), Mm(y0)),
                            bezier: false,
                        },
                        LinePoint {
                            p: Point::new(Mm(x1), Mm(y1)),
                            bezier: false,
                        },
                        LinePoint {
                            p: Point::new(Mm(x0), Mm(y1)),
                            bezier: false,
                        },
                    ],
                });
            }
        }
    }

    Ok(vec![
        Op::SetFillColor {
            col: Color::Rgb(Rgb {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                icc_profile: None,
            }),
        },
        Op::DrawPolygon {
            polygon: Polygon {
                rings,
                mode: PaintMode::Fill,
                winding_order: WindingOrder::NonZero,
            },
        },
    ])
}

/// Encodes `data` as an 8-bit grayscale PNG without depending on the `image`
/// crate (used by `checkin.rs` to serve QR check-in codes to browsers).
pub(crate) fn qr_code_png(data: &str) -> Result<Vec<u8>, ApiError> {
    let code = QrCode::new(data.as_bytes())
        .map_err(|err| pdf_error("building the verification QR code", err))?;
    let modules = code.width();
    let quiet = 4usize;
    let total_modules = modules + quiet * 2;
    let scale = (240usize / total_modules).max(4);
    let dim = (total_modules * scale) as u32;

    let mut raw = Vec::with_capacity((dim as usize) * (dim as usize + 1));
    for py in 0..dim as usize {
        raw.push(0u8); // PNG filter type: None
        let my = py / scale;
        for px in 0..dim as usize {
            let mx = px / scale;
            let dark = my >= quiet
                && my < quiet + modules
                && mx >= quiet
                && mx < quiet + modules
                && code[(mx - quiet, my - quiet)] == qrcode::Color::Dark;
            raw.push(if dark { 0x00 } else { 0xff });
        }
    }

    Ok(encode_grayscale_png(dim, dim, &raw))
}

fn encode_grayscale_png(width: u32, height: u32, scanlines: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 0; // color type: grayscale
    write_png_chunk(&mut out, *b"IHDR", &ihdr);

    // Uncompressed zlib stream (RFC 1950 + stored DEFLATE blocks + Adler-32).
    let mut zlib = Vec::with_capacity(scanlines.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < scanlines.len() {
        let end = (offset + 65_535).min(scanlines.len());
        let is_final = end == scanlines.len();
        let len = (end - offset) as u16;
        zlib.push(u8::from(is_final));
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&scanlines[offset..end]);
        offset = end;
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in scanlines {
        s1 = (s1 + u32::from(b)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    zlib.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
    write_png_chunk(&mut out, *b"IDAT", &zlib);

    write_png_chunk(&mut out, *b"IEND", &[]);
    out
}

fn write_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc = 0xffff_ffffu32;
    for &byte in kind.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

/// The verification block printed at the bottom of every document.
struct VerificationStamp<'a> {
    url: &'a str,
    token: &'a str,
    issued_at: &'a str,
}

const PAGE_WIDTH_MM: f32 = 210.0;
const PAGE_HEIGHT_MM: f32 = 297.0;
const MARGIN_MM: f32 = 20.0;
const LINE_MM: f32 = 6.0;

fn heading_color() -> Color {
    Color::Rgb(Rgb {
        r: 0.10,
        g: 0.24,
        b: 0.43,
        icc_profile: None,
    })
}

fn body_color() -> Color {
    Color::Rgb(Rgb {
        r: 0.13,
        g: 0.13,
        b: 0.13,
        icc_profile: None,
    })
}

fn muted_color() -> Color {
    Color::Rgb(Rgb {
        r: 0.4,
        g: 0.4,
        b: 0.4,
        icc_profile: None,
    })
}

/// Builds a document's pages top-to-bottom, one line at a time, starting a
/// fresh page automatically when content would run past the bottom margin —
/// deliberately not `printpdf`'s HTML/CSS renderer (the "html" feature pulls
/// in a full layout engine, `azul`/`taffy`/`rust-fontconfig`, which bloats
/// every one of this crate's two dozen e2e test binaries enough to exhaust
/// CI's runner disk; a report card's fixed, simple structure doesn't need
/// one). English text uses `printpdf`'s bundled built-in fonts only; an
/// Arabic/Urdu document additionally shapes narrative lines through
/// `pdf_text.rs` against the embedded Noto Naskh Arabic font (see
/// `label_line`) — the course table itself stays English/Latin monospace
/// in every locale (`pdf_labels.rs`'s own doc comment says why).
struct PageBuilder<'a> {
    pages: Vec<PdfPage>,
    ops: Vec<Op>,
    in_text: bool,
    y: f32,
    rtl: Option<&'a pdf_text::ArabicFonts>,
}

impl<'a> PageBuilder<'a> {
    fn new(rtl: Option<&'a pdf_text::ArabicFonts>) -> Self {
        Self {
            pages: Vec::new(),
            ops: Vec::new(),
            in_text: false,
            y: PAGE_HEIGHT_MM - MARGIN_MM,
            rtl,
        }
    }

    fn start_text(&mut self) {
        if !self.in_text {
            self.ops.push(Op::StartTextSection);
            self.in_text = true;
        }
    }

    fn end_text(&mut self) {
        if self.in_text {
            self.ops.push(Op::EndTextSection);
            self.in_text = false;
        }
    }

    fn break_page_if_needed(&mut self, needed_mm: f32) {
        if self.y - needed_mm < MARGIN_MM {
            self.end_text();
            self.pages.push(PdfPage::new(
                Mm(PAGE_WIDTH_MM),
                Mm(PAGE_HEIGHT_MM),
                std::mem::take(&mut self.ops),
            ));
            self.y = PAGE_HEIGHT_MM - MARGIN_MM;
        }
    }

    fn line(&mut self, x_mm: f32, font: BuiltinFont, size: f32, color: Color, text: &str) {
        self.break_page_if_needed(LINE_MM);
        self.start_text();
        self.ops.push(Op::SetFillColor { col: color });
        self.ops.push(Op::SetFont {
            font: PdfFontHandle::Builtin(font),
            size: Pt(size),
        });
        let pos = Point::new(Mm(x_mm), Mm(self.y));
        self.ops.push(Op::SetTextMatrix {
            matrix: TextMatrix::Translate(pos.x, pos.y),
        });
        self.ops.push(Op::ShowText {
            items: vec![TextItem::Text(text.to_owned())],
        });
        self.y -= LINE_MM;
    }

    /// Like `line`, but shapes `text` for real when this document is
    /// Arabic/Urdu (mixed Latin/numeric runs included -- see
    /// `pdf_text.rs`), rather than sending it through the standard-14
    /// fonts' own WinAnsi (Latin-only) encoding. Used for every narrative
    /// line: fixed template text (`pdf_labels.rs`) and organisation/
    /// student/term names alike, since any of them could themselves be
    /// entered in Arabic script by an Arabic-locale organisation's staff.
    ///
    /// Right-margin anchored: `x_mm` is the same distance from
    /// the right edge that an English document's own lines keep from the
    /// left, and the line's actual left edge is `PAGE_WIDTH_MM - x_mm`
    /// minus its own rendered width (`pdf_text::rtl_line_width_pt`) --
    /// clamped to never start left of `x_mm` itself, so a pathologically
    /// long line still respects the left margin rather than running off
    /// the page.
    fn label_line(&mut self, x_mm: f32, bold: bool, size: f32, color: Color, text: &str) {
        let Some(arabic) = self.rtl else {
            let font = if bold {
                BuiltinFont::HelveticaBold
            } else {
                BuiltinFont::Helvetica
            };
            return self.line(x_mm, font, size, color, text);
        };
        self.break_page_if_needed(LINE_MM);
        self.start_text();
        let latin_font = if bold {
            BuiltinFont::HelveticaBold
        } else {
            BuiltinFont::Helvetica
        };
        let start_x_mm = if arabic.is_rtl() {
            let width_mm = Mm::from(Pt(pdf_text::rtl_line_width_pt(arabic, bold, size, text))).0;
            (PAGE_WIDTH_MM - x_mm - width_mm).max(x_mm)
        } else {
            x_mm
        };
        let pos = Point::new(Mm(start_x_mm), Mm(self.y));
        self.ops.extend(pdf_text::rtl_line_ops(
            pos, arabic, bold, latin_font, size, color, text,
        ));
        self.y -= LINE_MM;
    }

    fn gap(&mut self, mm: f32) {
        self.y -= mm;
    }

    /// Draws a vector QR code of `size_mm` x `size_mm` at `x_mm` from the left,
    /// just below the current cursor.
    fn qr_code(&mut self, data: &str, size_mm: f32, x_mm: f32) -> Result<(), ApiError> {
        self.break_page_if_needed(size_mm);
        self.end_text();
        let y_mm = self.y - size_mm;
        self.ops.extend(qr_code_ops(data, x_mm, y_mm, size_mm)?);
        self.y -= size_mm;
        Ok(())
    }

    fn finish(mut self) -> Vec<PdfPage> {
        self.end_text();
        if !self.ops.is_empty() || self.pages.is_empty() {
            self.pages.push(PdfPage::new(
                Mm(PAGE_WIDTH_MM),
                Mm(PAGE_HEIGHT_MM),
                self.ops,
            ));
        }
        self.pages
    }
}

/// Renders one term's (or every term's) results into a PDF: an org header,
/// one course table per term with that term's GPA, a cumulative GPA line
/// when there's more than one term, and a verification block (QR + printed
/// code) at the bottom.
/// A document's academic content: every published result row it covers
/// (one term's, or every term's), each of those terms' own GPA, and —
/// for a transcript, not a single-term report card — the cumulative GPA
/// across all of them.
struct Results<'a> {
    rows: &'a [CourseRow],
    term_gpas: &'a [TermGpa],
    cgpa: Option<f64>,
}

fn render_pdf(
    organization_name: &str,
    student: &Student,
    document_title: &str,
    results: Results<'_>,
    stamp: &VerificationStamp<'_>,
    locale: DocumentLocale,
) -> Result<Vec<u8>, ApiError> {
    let Results {
        rows,
        term_gpas,
        cgpa,
    } = results;
    let mut terms: Vec<(Uuid, &str)> = Vec::new();
    for row in rows {
        if !terms.iter().any(|(id, _)| *id == row.term_id) {
            terms.push((row.term_id, &row.term_name));
        }
    }

    let mut doc = PdfDocument::new(document_title);
    let shaped_script = match locale {
        DocumentLocale::Ar | DocumentLocale::Ur | DocumentLocale::Fa | DocumentLocale::Ps => {
            Some(pdf_text::ShapedScript::Arabic)
        }
        DocumentLocale::Bn => Some(pdf_text::ShapedScript::Bengali),
        DocumentLocale::Hi => Some(pdf_text::ShapedScript::Devanagari),
        DocumentLocale::En | DocumentLocale::Fr | DocumentLocale::Tr => None,
    };
    let shaped = shaped_script.map(|script| pdf_text::ArabicFonts::load_script(&mut doc, script));
    let mut page = PageBuilder::new(shaped.as_ref());

    page.label_line(MARGIN_MM, true, 18.0, heading_color(), organization_name);
    page.label_line(MARGIN_MM, false, 13.0, body_color(), document_title);
    page.label_line(
        MARGIN_MM,
        false,
        10.0,
        muted_color(),
        &pdf_labels::student_line(locale, &student.display_name, &student.student_id),
    );
    page.gap(4.0);

    if terms.is_empty() {
        page.label_line(
            MARGIN_MM,
            false,
            11.0,
            body_color(),
            pdf_labels::no_published_results(locale),
        );
    }

    for (term_id, term_name) in &terms {
        page.gap(4.0);
        page.label_line(MARGIN_MM, true, 12.0, heading_color(), term_name);
        page.gap(2.0);
        page.line(
            MARGIN_MM,
            BuiltinFont::CourierBold,
            9.0,
            body_color(),
            &format!(
                "{:<32}{:>8}{:>9}{:>7}{:>8}",
                "Course", "Credit", "Percent", "Grade", "Points"
            ),
        );
        for row in rows.iter().filter(|row| row.term_id == *term_id) {
            let course = format!("{} {}", row.course_code, row.course_title);
            let course: String = if course.chars().count() > 32 {
                course.chars().take(29).collect::<String>() + "..."
            } else {
                course
            };
            page.line(
                MARGIN_MM,
                BuiltinFont::Courier,
                9.0,
                body_color(),
                &format!(
                    "{:<32}{:>8}{:>8}%{:>7}{:>8}",
                    course,
                    format_points(row.credit_hours),
                    format_points(row.percent),
                    row.band_label.as_deref().unwrap_or("-"),
                    format_points(row.grade_points),
                ),
            );
        }
        page.gap(2.0);
        if let Some(term_gpa) = term_gpas.iter().find(|gpa| gpa.term_id == *term_id) {
            page.label_line(
                MARGIN_MM,
                true,
                10.0,
                body_color(),
                &pdf_labels::term_gpa_line(
                    locale,
                    &format_points(term_gpa.gpa),
                    &format_points(term_gpa.credit_hours),
                ),
            );
        }
    }

    if let Some(cgpa) = cgpa {
        page.gap(6.0);
        page.label_line(
            MARGIN_MM,
            true,
            13.0,
            heading_color(),
            &pdf_labels::cumulative_gpa_line(locale, &format_points(cgpa)),
        );
    }

    page.gap(10.0);
    page.qr_code(stamp.url, 25.0, MARGIN_MM)?;
    page.gap(2.0);
    page.label_line(
        MARGIN_MM,
        false,
        9.0,
        muted_color(),
        &pdf_labels::verification_code_line(locale, stamp.token),
    );
    page.label_line(
        MARGIN_MM,
        false,
        9.0,
        muted_color(),
        &pdf_labels::verify_at_line(locale, stamp.url),
    );
    page.label_line(
        MARGIN_MM,
        false,
        9.0,
        muted_color(),
        &pdf_labels::issued_line(locale, stamp.issued_at),
    );

    let doc = doc.with_pages(page.finish());
    Ok(doc.save(&PdfSaveOptions::default(), &mut Vec::new()))
}

/// The `X-Verification-Code` header carries the same code printed on the
/// document and encoded in its QR, so a caller can link to
/// `GET /v1/verify/{token}` without having to parse the PDF for it.
pub(crate) const VERIFICATION_CODE_HEADER: &str = "x-verification-code";

pub(crate) fn pdf_response(file_name: &str, token: &str, bytes: Vec<u8>) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{file_name}\""),
            ),
            (
                header::HeaderName::from_static(VERIFICATION_CODE_HEADER),
                token.to_owned(),
            ),
        ],
        bytes,
    )
        .into_response()
}

async fn report_card_pdf(
    state: &AppState,
    tenant: &Tenant,
    conn: &mut PgConnection,
    student: &Student,
    term_id: Uuid,
    issued_by: Uuid,
) -> Result<Response, ApiError> {
    let rows = fetch_course_rows(conn, student.user_id, Some(term_id)).await?;
    if rows.is_empty() {
        return Err(ApiError::NotFound(
            "No published results for that term".into(),
        ));
    }
    let term_name = rows[0].term_name.clone();
    let gpa_summary: GpaSummary = compute_gpa(conn, student).await?;
    let term_gpas: Vec<TermGpa> = gpa_summary
        .terms
        .into_iter()
        .filter(|gpa| gpa.term_id == term_id)
        .collect();

    let (token, issued_at) = issue_verification(
        conn,
        student.user_id,
        "report_card",
        Some(term_id),
        issued_by,
    )
    .await?;
    let verify_url = format!(
        "{}/v1/verify/{token}",
        credentials::sign_in_url(state, tenant).await
    );
    let locale = DocumentLocale::parse(&tenant.record.default_locale);
    let bytes = render_pdf(
        &tenant.record.name,
        student,
        &pdf_labels::document_title_report_card(locale, &term_name),
        Results {
            rows: &rows,
            term_gpas: &term_gpas,
            cgpa: None,
        },
        &VerificationStamp {
            url: &verify_url,
            token: &token,
            issued_at: &issued_at,
        },
        locale,
    )?;
    Ok(pdf_response("report-card.pdf", &token, bytes))
}

async fn transcript_pdf(
    state: &AppState,
    tenant: &Tenant,
    conn: &mut PgConnection,
    student: &Student,
    issued_by: Uuid,
) -> Result<Response, ApiError> {
    let rows = fetch_course_rows(conn, student.user_id, None).await?;
    let gpa_summary: GpaSummary = compute_gpa(conn, student).await?;

    let (token, issued_at) =
        issue_verification(conn, student.user_id, "transcript", None, issued_by).await?;
    let verify_url = format!(
        "{}/v1/verify/{token}",
        credentials::sign_in_url(state, tenant).await
    );
    let locale = DocumentLocale::parse(&tenant.record.default_locale);
    let bytes = render_pdf(
        &tenant.record.name,
        student,
        pdf_labels::document_title_transcript(locale),
        Results {
            rows: &rows,
            term_gpas: &gpa_summary.terms,
            cgpa: gpa_summary.cgpa,
        },
        &VerificationStamp {
            url: &verify_url,
            token: &token,
            issued_at: &issued_at,
        },
        locale,
    )?;
    Ok(pdf_response("transcript.pdf", &token, bytes))
}

#[utoipa::path(
    get,
    path = "/v1/me/report-card/{term_id}",
    tag = "grading",
    security(("bearer" = [])),
    params(("term_id" = Uuid, Path, description = "Term id")),
    responses(
        (status = 200, description = "Report card PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 404, description = "The signed-in user isn't a student, or has no published results for that term", body = ProblemDetails)
    )
)]
async fn my_report_card(
    State(state): State<AppState>,
    access: Access,
    Path(term_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, access.user_id()).await?;
    report_card_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        term_id,
        access.user_id(),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}/report-card/{term_id}",
    tag = "grading",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Student user id"),
        ("term_id" = Uuid, Path, description = "Term id")
    ),
    responses(
        (status = 200, description = "Report card PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 403, description = "Missing user.view or student.admit", body = ProblemDetails),
        (status = 404, description = "No such student, or no published results for that term", body = ProblemDetails)
    )
)]
async fn student_report_card(
    State(state): State<AppState>,
    access: Access,
    Path((student_id, term_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !student_can_view(&access, &student_resource(&student)) {
        return Err(forbidden());
    }
    report_card_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        term_id,
        access.user_id(),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/v1/me/transcript",
    tag = "grading",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Transcript PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 404, description = "The signed-in user isn't a student", body = ProblemDetails)
    )
)]
async fn my_transcript(
    State(state): State<AppState>,
    access: Access,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, access.user_id()).await?;
    transcript_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        access.user_id(),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}/transcript",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Transcript PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 403, description = "Missing user.view or student.admit", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn student_transcript(
    State(state): State<AppState>,
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !student_can_view(&access, &student_resource(&student)) {
        return Err(forbidden());
    }
    transcript_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        access.user_id(),
    )
    .await
}

/// A linked student's report card, for their guardian (PLAN.md §6's
/// guardian portal's "grades" bullet) — the same document as
/// [`student_report_card`], gated by [`guardian_can_view`] instead of an
/// `Access` permission.
#[utoipa::path(
    get,
    path = "/v1/guardian/students/{id}/report-card/{term_id}",
    tag = "grading",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Student user id"),
        ("term_id" = Uuid, Path, description = "Term id")
    ),
    responses(
        (status = 200, description = "Report card PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 403, description = "Not a guardian of this student", body = ProblemDetails),
        (status = 404, description = "No such student, or no published results for that term", body = ProblemDetails)
    )
)]
async fn guardian_student_report_card(
    State(state): State<AppState>,
    access: Access,
    Path((student_id, term_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !guardian_can_view(&mut conn, access.user_id(), student_id).await? {
        return Err(forbidden());
    }
    report_card_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        term_id,
        access.user_id(),
    )
    .await
}

/// A linked student's transcript, for their guardian (PLAN.md §6's
/// guardian portal's "grades" bullet) — the same document as
/// [`student_transcript`], gated by [`guardian_can_view`] instead of an
/// `Access` permission.
#[utoipa::path(
    get,
    path = "/v1/guardian/students/{id}/transcript",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Transcript PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 403, description = "Not a guardian of this student", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn guardian_student_transcript(
    State(state): State<AppState>,
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !guardian_can_view(&mut conn, access.user_id(), student_id).await? {
        return Err(forbidden());
    }
    transcript_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        access.user_id(),
    )
    .await
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VerificationResult {
    /// `report_card` or `transcript`.
    pub kind: String,
    pub student_name: String,
    /// Set only for a `report_card`.
    pub term_name: Option<String>,
    /// That term's GPA, for a `report_card`.
    pub gpa: Option<f64>,
    /// The student's current cumulative GPA, for a `transcript` — computed
    /// live, so it reflects any term published since this document was
    /// issued (the same way the document's own numbers would today).
    pub cgpa: Option<f64>,
    pub issued_at: String,
}

/// Confirms a report card or transcript is genuine, without needing the
/// original file or the student's login — what the QR code on the document
/// links to. Public and tenant-scoped, like `public.rs`'s own endpoints.
#[utoipa::path(
    get,
    path = "/v1/verify/{token}",
    tag = "grading",
    params(("token" = String, Path, description = "The document's printed verification code")),
    responses(
        (status = 200, description = "The document is genuine", body = VerificationResult),
        (status = 404, description = "No such verification code", body = ProblemDetails)
    )
)]
async fn verify(
    tenant: Tenant,
    Path(token): Path<String>,
) -> Result<Json<VerificationResult>, ApiError> {
    let hash = Sha256::digest(token.as_bytes()).to_vec();
    let mut conn = tenant.db.acquire().await?;
    #[derive(sqlx::FromRow)]
    struct VerificationRow {
        student_user_id: Uuid,
        kind: String,
        term_id: Option<Uuid>,
        issued_at: String,
    }
    let record: VerificationRow = sqlx::query_as(
        "SELECT student_user_id, kind, term_id, to_json(issued_at) #>> '{}' AS issued_at \
         FROM report_card_verifications WHERE token_hash = $1",
    )
    .bind(&hash)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such verification code".into()))?;

    let student = fetch_student(&mut conn, record.student_user_id).await?;
    let gpa_summary = compute_gpa(&mut conn, &student).await?;
    let (term_name, gpa, cgpa) = match record.term_id {
        Some(term_id) => {
            let term = gpa_summary
                .terms
                .iter()
                .find(|term| term.term_id == term_id);
            (
                term.map(|term| term.term_name.clone()),
                term.map(|term| term.gpa),
                None,
            )
        }
        None => (None, None, gpa_summary.cgpa),
    };

    Ok(Json(VerificationResult {
        kind: record.kind,
        student_name: student.display_name,
        term_name,
        gpa,
        cgpa,
        issued_at: record.issued_at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_register_without_a_path_conflict() {
        // Each handler grouped in one `routes!(...)` call must share the same
        // path (only differing by method) -- axum's router panics at
        // construction time otherwise. `my_report_card`/`student_report_card`
        // and `my_transcript`/`student_transcript` are distinct paths, so
        // each needs its own `.routes(routes!(...))` call.
        let _ = routes();
    }

    fn sample_student() -> Student {
        Student {
            user_id: Uuid::nil(),
            student_id: "LHR26BSCS00017".into(),
            username: None,
            email: None,
            display_name: "Ali Raza".into(),
            first_name: "Ali".into(),
            last_name: "Raza".into(),
            date_of_birth: None,
            campus_id: None,
            department_id: None,
            program_id: None,
            current_level_id: None,
            status: "active".into(),
            account_status: "active".into(),
            must_change_password: false,
            minor: false,
            admitted_on: "2026-08-01".into(),
        }
    }

    fn sample_row(term_id: Uuid, term_name: &str) -> CourseRow {
        CourseRow {
            term_id,
            term_name: term_name.into(),
            course_code: "CS101".into(),
            course_title: "Programming Fundamentals".into(),
            credit_hours: 3.0,
            percent: 79.0,
            band_label: Some("B".into()),
            grade_points: 3.0,
        }
    }

    #[test]
    fn renders_a_report_card_with_an_embedded_verification_qr_code() {
        let term_id = Uuid::nil();
        let rows = vec![sample_row(term_id, "Fall 2026")];
        let term_gpas = vec![TermGpa {
            term_id,
            term_name: "Fall 2026".into(),
            gpa: 3.0,
            credit_hours: 3.0,
        }];
        let bytes = render_pdf(
            "High Physics School",
            &sample_student(),
            "Report Card — Fall 2026",
            Results {
                rows: &rows,
                term_gpas: &term_gpas,
                cgpa: None,
            },
            &VerificationStamp {
                url: "https://hps.modernlms.app/v1/verify/abc123",
                token: "abc123",
                issued_at: "2026-09-22T00:00:00Z",
            },
            DocumentLocale::En,
        )
        .expect("renders");

        assert!(bytes.starts_with(b"%PDF"), "output must be a PDF");
        let ops = qr_code_ops("https://hps.modernlms.app/v1/verify/abc123", 20.0, 20.0, 25.0)
            .expect("qr_code_ops");
        assert!(
            ops.iter().any(|op| matches!(op, Op::DrawPolygon { polygon } if !polygon.rings.is_empty())),
            "the QR code must be drawn with vector polygon ops"
        );
        let png = qr_code_png("https://hps.modernlms.app/v1/verify/abc123").expect("qr_code_png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "checkin QR must be valid PNG");
    }

    #[test]
    fn renders_a_transcript_with_a_cumulative_gpa_line() {
        let term1 = Uuid::nil();
        let term2 = new_id();
        let rows = vec![
            sample_row(term1, "Fall 2026"),
            sample_row(term2, "Spring 2027"),
        ];
        let term_gpas = vec![
            TermGpa {
                term_id: term1,
                term_name: "Fall 2026".into(),
                gpa: 3.0,
                credit_hours: 3.0,
            },
            TermGpa {
                term_id: term2,
                term_name: "Spring 2027".into(),
                gpa: 4.0,
                credit_hours: 3.0,
            },
        ];
        let bytes = render_pdf(
            "High Physics School",
            &sample_student(),
            "Academic Transcript",
            Results {
                rows: &rows,
                term_gpas: &term_gpas,
                cgpa: Some(3.5),
            },
            &VerificationStamp {
                url: "https://hps.modernlms.app/v1/verify/xyz789",
                token: "xyz789",
                issued_at: "2026-09-22T00:00:00Z",
            },
            DocumentLocale::En,
        )
        .expect("renders");

        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn renders_arabic_and_urdu_report_cards_with_shaped_text() {
        let term_id = Uuid::nil();
        let rows = vec![sample_row(term_id, "Fall 2026")];
        let term_gpas = vec![TermGpa {
            term_id,
            term_name: "Fall 2026".into(),
            // Deliberately distinct from `credit_hours` and `cgpa` below --
            // three equal values would mask a run-splitting bug that swaps
            // which figure lands next to which label.
            gpa: 3.42,
            credit_hours: 15.0,
        }];
        for locale in [
            DocumentLocale::Ar,
            DocumentLocale::Ur,
            DocumentLocale::Fa,
            DocumentLocale::Ps,
            DocumentLocale::Bn,
            DocumentLocale::Hi,
        ] {
            let title = pdf_labels::document_title_report_card(locale, "Fall 2026");
            let bytes = render_pdf(
                "High Physics School",
                &sample_student(),
                &title,
                Results {
                    rows: &rows,
                    term_gpas: &term_gpas,
                    cgpa: Some(3.58),
                },
                &VerificationStamp {
                    url: "https://hps.modernlms.app/v1/verify/abc123",
                    token: "abc123",
                    issued_at: "2026-09-22T00:00:00Z",
                },
                locale,
            )
            .unwrap_or_else(|err| panic!("{locale:?} renders: {err}"));
            assert!(
                bytes.starts_with(b"%PDF"),
                "{locale:?} output must be a PDF"
            );
            // The embedded Noto Naskh Arabic font (subsetted, so /FontFile2
            // — the TrueType embedding stream — is the sentinel for "a real
            // extra font landed in this document", not just the QR image
            // and the two standard-14 fonts every English document has).
            let contains = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
            assert!(
                contains(b"/FontFile2"),
                "{locale:?} output must embed the Arabic font"
            );
        }
    }

    #[test]
    fn rtl_lines_are_right_margin_anchored() {
        // Regression test: a left-anchored RTL line was the
        // real, visible gap this module's own doc comment used to flag as
        // out of reach. A longer line must start further left (a smaller
        // x) than a shorter one -- both anchored to the same right margin
        // -- and neither may start left of the page's own left margin.
        let mut doc = PdfDocument::new("test");
        let fonts = pdf_text::ArabicFonts::load(&mut doc);
        let mut page = PageBuilder::new(Some(&fonts));
        page.label_line(MARGIN_MM, false, 12.0, body_color(), "مرحبا");
        page.label_line(
            MARGIN_MM,
            false,
            12.0,
            body_color(),
            "مرحبا بكم جميعا في هذه المدرسة اليوم",
        );
        let pages = page.finish();
        let start_x_mm: Vec<f32> = pages[0]
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::SetTextMatrix {
                    matrix: TextMatrix::Translate(x, _),
                } => Some(Mm::from(*x).0),
                _ => None,
            })
            .collect();
        assert_eq!(start_x_mm.len(), 2, "{start_x_mm:?}");
        assert!(
            start_x_mm[1] < start_x_mm[0],
            "the longer line must start further left: {start_x_mm:?}"
        );
        for x in &start_x_mm {
            assert!(
                *x >= MARGIN_MM - 0.01,
                "a line must never start left of the left margin: {start_x_mm:?}"
            );
            assert!(
                *x < PAGE_WIDTH_MM - MARGIN_MM,
                "a line must start left of the right margin: {start_x_mm:?}"
            );
        }
    }
}
