//! Document templates: certificates (PLAN.md §6's own last clause,
//! after custom fields and approval workflows). An admin defines a
//! reusable template (a title and a body, each optionally containing
//! `{name}`, `{date}` and `{organization}` placeholders); issuing one to a
//! student substitutes those placeholders and freezes the result onto its
//! own `certificate_issuances` row, so a later template edit never changes
//! a certificate already handed out. Each download renders a fresh PDF
//! (there's no object storage, the same reasoning `report_cards.rs`'s own
//! doc comment gives) carrying a verification code, printed and as a QR
//! code, that a third party can check via `GET /v1/verify/certificates/{token}`
//! without needing the file or the student's login -- `report_cards.rs`'s
//! own `report_card_verifications`/`verify()` pair, but on its own table:
//! that endpoint recomputes a *GPA* for its token, which a certificate has
//! no equivalent of, so reusing it would mean branching an already-subtle,
//! well-tested function on a `kind` rather than adding a small, separate
//! one; `qr_code_png` and `pdf_response` (`report_cards.rs`) are the only
//! pieces that generalise cleanly, so those are the ones reused directly.
//!
//! English/Latin only for now -- unlike `report_cards.rs`, a certificate's
//! narrative text is entirely admin-authored (no fixed template strings to
//! translate), so there's no `pdf_labels.rs`/`pdf_text.rs` locale story
//! here yet; see PROGRESS.md for what else this phase leaves out.
//!
//! A template's `kind` (`certificate`, `id_card` or `offer_letter`) is the
//! document types the plan names -- set once at creation and locked (an issuance freezes it
//! alongside the rendered text, so a document never changes kind
//! retroactively), it picks which PDF layout a download renders:
//! `render_certificate_pdf`'s landscape page for `certificate` and
//! `offer_letter` alike (an offer letter is prose, not a different
//! physical layout the way an ID card is), or `render_id_card_pdf`'s small
//! portrait card. Everything else -- templates, issuance, verification --
//! is shared. `admissions.rs`'s own `accept_application` auto-issues an
//! `offer_letter`-kind template (via [`template_by_kind`]/[`issue_to_student`])
//! if the org has defined one; templates/issuance/verification stay
//! otherwise identical to certificates and ID cards.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use printpdf::{
    BuiltinFont, Color, Mm, Op, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt,
    RawImage, Rgb, TextItem, TextMatrix, XObjectId, XObjectTransform,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::credentials;
use crate::report_cards::{pdf_response, qr_code_png};
use crate::students::{Student, can_view, fetch_student, student_resource};
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_templates, create_template))
        .routes(routes!(update_template, delete_template))
        .routes(routes!(issue_certificate, list_student_certificates))
        .routes(routes!(student_certificate_pdf))
        .routes(routes!(my_certificates))
        .routes(routes!(my_certificate_pdf))
        .routes(routes!(verify))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn require_manage(access: &Access) -> Result<(), ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)
}

fn pdf_error(context: &str, err: impl std::fmt::Display) -> ApiError {
    ApiError::Internal(anyhow::anyhow!("{context}: {err}"))
}

fn validate_template(title: &str, body: &str) -> Result<(String, String), ApiError> {
    let title = title.trim();
    let body = body.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    if body.is_empty() || body.chars().count() > 4000 {
        return Err(ApiError::Unprocessable(
            "Body must be 1–4000 characters".into(),
        ));
    }
    Ok((title.to_owned(), body.to_owned()))
}

/// A template's `kind` is set once at creation and never changed
/// afterwards (`update_template` has no `kind` field to accept).
fn validate_kind(kind: &str) -> Result<String, ApiError> {
    match kind {
        "certificate" | "id_card" | "offer_letter" => Ok(kind.to_owned()),
        other => Err(ApiError::Unprocessable(format!(
            "kind must be certificate, id_card or offer_letter, got {other}"
        ))),
    }
}

/// Substitutes `{name}`, `{date}` and `{organization}` -- the only
/// placeholders a template may use; anything else is left as literal text.
fn render_template(text: &str, name: &str, organization: &str, date: &str) -> String {
    text.replace("{name}", name)
        .replace("{organization}", organization)
        .replace("{date}", date)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CertificateTemplate {
    pub id: Uuid,
    pub title: String,
    pub body: String,
    /// `certificate`, `id_card` or `offer_letter`.
    pub kind: String,
}

/// `SELECT` for [`CertificateTemplate`] followed by the given clause.
macro_rules! template_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, title, body, kind FROM certificate_templates ",
            $rest
        )
    };
}

async fn fetch_template(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<CertificateTemplate, ApiError> {
    sqlx::query_as(template_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such certificate template".into()))
}

/// A template's own title/body are org configuration, visible to any
/// signed-in user the same way a custom field's own definition is
/// (`custom_fields.rs`'s own precedent) -- staff issuing a certificate need
/// to see the list to pick from, even without `org.settings.manage`
/// themselves. Only creating, editing or deleting one needs it.
#[utoipa::path(
    get,
    path = "/v1/certificate-templates",
    tag = "certificates",
    security(("bearer" = [])),
    responses((status = 200, description = "Templates", body = [CertificateTemplate]))
)]
async fn list_templates(access: Access) -> Result<Json<Vec<CertificateTemplate>>, ApiError> {
    Ok(Json(
        sqlx::query_as(template_select!("ORDER BY created_at"))
            .fetch_all(access.db())
            .await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TemplateBody {
    pub title: String,
    pub body: String,
    /// `certificate`, `id_card` or `offer_letter`; locked once created.
    pub kind: String,
}

#[utoipa::path(
    post,
    path = "/v1/certificate-templates",
    tag = "certificates",
    security(("bearer" = [])),
    request_body = TemplateBody,
    responses(
        (status = 201, description = "Created", body = CertificateTemplate),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid title, body or kind", body = ProblemDetails)
    )
)]
async fn create_template(
    access: Access,
    Json(body): Json<TemplateBody>,
) -> Result<(StatusCode, Json<CertificateTemplate>), ApiError> {
    require_manage(&access)?;
    let (title, body_text) = validate_template(&body.title, &body.body)?;
    let kind = validate_kind(&body.kind)?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO certificate_templates (id, title, body, kind) VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(&title)
    .bind(&body_text)
    .bind(&kind)
    .execute(access.db())
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(CertificateTemplate {
            id,
            title,
            body: body_text,
            kind,
        }),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TemplateUpdateBody {
    pub title: String,
    pub body: String,
}

#[utoipa::path(
    put,
    path = "/v1/certificate-templates/{id}",
    tag = "certificates",
    security(("bearer" = [])),
    request_body = TemplateUpdateBody,
    params(("id" = Uuid, Path, description = "Template id")),
    responses(
        (status = 200, description = "Updated", body = CertificateTemplate),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such template", body = ProblemDetails),
        (status = 422, description = "Invalid title or body", body = ProblemDetails)
    )
)]
async fn update_template(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<TemplateUpdateBody>,
) -> Result<Json<CertificateTemplate>, ApiError> {
    require_manage(&access)?;
    let (title, body) = validate_template(&body.title, &body.body)?;
    let mut tx = access.db().begin().await?;
    fetch_template(&mut tx, id).await?;
    sqlx::query(
        "UPDATE certificate_templates SET title = $2, body = $3, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(&body)
    .execute(&mut *tx)
    .await?;
    let template = fetch_template(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(template))
}

#[utoipa::path(
    delete,
    path = "/v1/certificate-templates/{id}",
    tag = "certificates",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Template id")),
    responses(
        (status = 204, description = "Deleted; already-issued certificates keep their rendered text"),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such template", body = ProblemDetails)
    )
)]
async fn delete_template(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    require_manage(&access)?;
    let result = sqlx::query("DELETE FROM certificate_templates WHERE id = $1")
        .bind(id)
        .execute(access.db())
        .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such certificate template".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CertificateIssuance {
    pub id: Uuid,
    pub template_id: Option<Uuid>,
    pub rendered_title: String,
    /// `certificate`, `id_card` or `offer_letter`, copied from the template
    /// at issue time.
    pub kind: String,
    pub issued_at: String,
}

/// `SELECT` for [`CertificateIssuance`] followed by the given clause.
macro_rules! issuance_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, template_id, rendered_title, kind, \
             to_json(issued_at) #>> '{}' AS issued_at \
             FROM certificate_issuances ",
            $rest
        )
    };
}

/// The org's own template of `kind`, oldest first -- for a caller that
/// picks one automatically rather than letting staff choose (only
/// `admissions.rs`'s own offer-letter auto-issue on accept today). `None`
/// if the org hasn't defined one, which the caller treats as "nothing to
/// issue" rather than an error.
pub(crate) async fn template_by_kind(
    conn: &mut PgConnection,
    kind: &str,
) -> Result<Option<CertificateTemplate>, ApiError> {
    Ok(sqlx::query_as(template_select!(
        "WHERE kind = $1 ORDER BY created_at LIMIT 1"
    ))
    .bind(kind)
    .fetch_optional(conn)
    .await?)
}

/// Renders and inserts one issuance of `template` to `student_id`, inside
/// the caller's own transaction -- shared by [`issue_certificate`]'s HTTP
/// handler and `admissions.rs`'s own offer-letter auto-issue, which needs
/// no separate authorization check of its own since `accept_application`
/// already required `student.admit` at the same placement to create the
/// student account in the first place.
pub(crate) async fn issue_to_student(
    tx: &mut PgConnection,
    template: &CertificateTemplate,
    student_id: Uuid,
    student_display_name: &str,
    organization_name: &str,
    issued_by: Uuid,
) -> Result<CertificateIssuance, ApiError> {
    let today: String = sqlx::query_scalar("SELECT to_json(current_date) #>> '{}'")
        .fetch_one(&mut *tx)
        .await?;
    let rendered_title = render_template(
        &template.title,
        student_display_name,
        organization_name,
        &today,
    );
    let rendered_body = render_template(
        &template.body,
        student_display_name,
        organization_name,
        &today,
    );
    let id = new_id();
    let issued_at: String = sqlx::query_scalar(
        "INSERT INTO certificate_issuances \
         (id, template_id, student_user_id, rendered_title, rendered_body, kind, issued_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         RETURNING to_json(issued_at) #>> '{}'",
    )
    .bind(id)
    .bind(template.id)
    .bind(student_id)
    .bind(&rendered_title)
    .bind(&rendered_body)
    .bind(&template.kind)
    .bind(issued_by)
    .fetch_one(&mut *tx)
    .await?;
    Ok(CertificateIssuance {
        id,
        template_id: Some(template.id),
        rendered_title,
        kind: template.kind.clone(),
        issued_at,
    })
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IssueCertificateBody {
    pub template_id: Uuid,
}

#[utoipa::path(
    post,
    path = "/v1/students/{id}/certificates",
    tag = "certificates",
    security(("bearer" = [])),
    request_body = IssueCertificateBody,
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 201, description = "Issued", body = CertificateIssuance),
        (status = 403, description = "Missing student.admit for this student", body = ProblemDetails),
        (status = 404, description = "No such student or template", body = ProblemDetails)
    )
)]
async fn issue_certificate(
    access: Access,
    Path(student_id): Path<Uuid>,
    Json(body): Json<IssueCertificateBody>,
) -> Result<(StatusCode, Json<CertificateIssuance>), ApiError> {
    let mut tx = access.db().begin().await?;
    let student = fetch_student(&mut tx, student_id).await?;
    access.require(keys::STUDENT_ADMIT, &student_resource(&student))?;
    let template = fetch_template(&mut tx, body.template_id).await?;
    let organization_name = access.user.tenant.record.name.clone();
    let issuance = issue_to_student(
        &mut tx,
        &template,
        student_id,
        &student.display_name,
        &organization_name,
        access.user_id(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(issuance)))
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}/certificates",
    tag = "certificates",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Issued certificates, newest first", body = [CertificateIssuance]),
        (status = 403, description = "Missing user.view or student.admit", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn list_student_certificates(
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Json<Vec<CertificateIssuance>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !can_view(&access, &student_resource(&student)) {
        return Err(forbidden());
    }
    Ok(Json(
        sqlx::query_as(issuance_select!(
            "WHERE student_user_id = $1 ORDER BY issued_at DESC"
        ))
        .bind(student_id)
        .fetch_all(&mut *conn)
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/certificates",
    tag = "certificates",
    security(("bearer" = [])),
    responses((status = 200, description = "The signed-in student's own issued certificates, newest first", body = [CertificateIssuance]))
)]
async fn my_certificates(access: Access) -> Result<Json<Vec<CertificateIssuance>>, ApiError> {
    Ok(Json(
        sqlx::query_as(issuance_select!(
            "WHERE student_user_id = $1 ORDER BY issued_at DESC"
        ))
        .bind(access.user_id())
        .fetch_all(access.db())
        .await?,
    ))
}

/// Inserts a fresh verification row for an already-issued certificate and
/// returns its plaintext token (given to the caller once, only the SHA-256
/// hash is stored) and its own `issued_at` -- `report_cards.rs`'s own
/// `issue_verification`, minted per-download rather than per-issuance so an
/// old download's token never has to be reconstructed from a stored hash.
async fn issue_certificate_verification(
    conn: &mut PgConnection,
    issuance_id: Uuid,
) -> Result<(String, String), ApiError> {
    let bytes: [u8; 32] = rand::random();
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let hash = Sha256::digest(token.as_bytes()).to_vec();
    let issued_at: String = sqlx::query_scalar(
        "INSERT INTO certificate_verifications (id, token_hash, issuance_id) \
         VALUES ($1, $2, $3) RETURNING to_json(issued_at) #>> '{}'",
    )
    .bind(new_id())
    .bind(&hash)
    .bind(issuance_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok((token, issued_at))
}

struct VerificationStamp<'a> {
    url: &'a str,
    token: &'a str,
    issued_at: &'a str,
}

const PAGE_WIDTH_MM: f32 = 297.0;
const PAGE_HEIGHT_MM: f32 = 210.0;
const MARGIN_MM: f32 = 20.0;

/// ID-1 card proportions (85.6 × 54mm) turned portrait and scaled up
/// slightly for legibility at this app's own font sizes, rather than the
/// exact bank-card size a real embosser would use.
const ID_CARD_WIDTH_MM: f32 = 54.0;
const ID_CARD_HEIGHT_MM: f32 = 85.6;
const ID_CARD_MARGIN_MM: f32 = 4.0;

/// A rough per-character advance for the standard-14 fonts, used only to
/// centre a line -- not exact glyph metrics (see `pdf_text.rs`'s own doc
/// comment for what real shaping/metrics would take), close enough for a
/// short, large-print certificate line.
const AVG_CHAR_WIDTH_EM: f32 = 0.52;
const MM_PER_PT: f32 = 0.3528;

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
        r: 0.45,
        g: 0.45,
        b: 0.45,
        icc_profile: None,
    })
}

/// Places lines on a single page, top-to-bottom or centred -- a certificate
/// or ID card is short and fixed enough not to need `report_cards.rs`'s own
/// `PageBuilder` (multi-page, RTL-aware); see this module's own doc
/// comment for why that one isn't reused directly. Sized at construction
/// (rather than fixed module constants) so the same builder serves both
/// the certificate's landscape page and the ID card's small portrait one.
struct CertBuilder {
    ops: Vec<Op>,
    in_text: bool,
    width_mm: f32,
    height_mm: f32,
    margin_mm: f32,
}

impl CertBuilder {
    fn new(width_mm: f32, height_mm: f32, margin_mm: f32) -> Self {
        Self {
            ops: Vec::new(),
            in_text: false,
            width_mm,
            height_mm,
            margin_mm,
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

    fn line(
        &mut self,
        x_mm: f32,
        y_mm: f32,
        font: BuiltinFont,
        size: f32,
        color: Color,
        text: &str,
    ) {
        self.start_text();
        self.ops.push(Op::SetFillColor { col: color });
        self.ops.push(Op::SetFont {
            font: PdfFontHandle::Builtin(font),
            size: Pt(size),
        });
        let pos = Point::new(Mm(x_mm), Mm(y_mm));
        self.ops.push(Op::SetTextMatrix {
            matrix: TextMatrix::Translate(pos.x, pos.y),
        });
        self.ops.push(Op::ShowText {
            items: vec![TextItem::Text(text.to_owned())],
        });
    }

    fn centered_line(&mut self, y_mm: f32, font: BuiltinFont, size: f32, color: Color, text: &str) {
        let approx_width_mm = text.chars().count() as f32 * size * AVG_CHAR_WIDTH_EM * MM_PER_PT;
        let x = ((self.width_mm - approx_width_mm) / 2.0).max(self.margin_mm);
        self.line(x, y_mm, font, size, color, text);
    }

    fn image(&mut self, id: &XObjectId, longest_side_px: f32, size_mm: f32, x_mm: f32, y_mm: f32) {
        self.end_text();
        let dpi = longest_side_px / (size_mm / 25.4);
        self.ops.push(Op::UseXobject {
            id: id.clone(),
            transform: XObjectTransform {
                translate_x: Some(Pt::from(Mm(x_mm))),
                translate_y: Some(Pt::from(Mm(y_mm))),
                dpi: Some(dpi),
                ..Default::default()
            },
        });
    }

    fn finish(mut self) -> Vec<PdfPage> {
        self.end_text();
        vec![PdfPage::new(
            Mm(self.width_mm),
            Mm(self.height_mm),
            self.ops,
        )]
    }
}

/// Renders a single landscape page: the organisation's name, the
/// certificate's own (already placeholder-substituted) title and body
/// text, and a verification block (QR + printed code) at the bottom-left.
fn render_certificate_pdf(
    organization_name: &str,
    student_name: &str,
    rendered_title: &str,
    rendered_body: &str,
    stamp: &VerificationStamp<'_>,
) -> Result<Vec<u8>, ApiError> {
    let mut doc = PdfDocument::new("Certificate");
    let mut page = CertBuilder::new(PAGE_WIDTH_MM, PAGE_HEIGHT_MM, MARGIN_MM);

    let mut y = PAGE_HEIGHT_MM - MARGIN_MM - 8.0;
    page.centered_line(
        y,
        BuiltinFont::HelveticaBold,
        12.0,
        muted_color(),
        &organization_name.to_uppercase(),
    );
    y -= 22.0;
    page.centered_line(
        y,
        BuiltinFont::HelveticaBold,
        26.0,
        heading_color(),
        rendered_title,
    );
    y -= 16.0;
    page.centered_line(
        y,
        BuiltinFont::Helvetica,
        12.0,
        muted_color(),
        "This certificate is presented to",
    );
    y -= 12.0;
    page.centered_line(
        y,
        BuiltinFont::HelveticaBold,
        19.0,
        heading_color(),
        student_name,
    );
    y -= 16.0;
    for line in rendered_body.lines() {
        page.centered_line(y, BuiltinFont::Helvetica, 12.0, body_color(), line);
        y -= 7.0;
    }

    let qr_png = qr_code_png(stamp.url)?;
    let image = RawImage::decode_from_bytes(&qr_png, &mut Vec::new())
        .map_err(|err| pdf_error("decoding the verification QR code", err))?;
    let longest_side_px = image.width.max(image.height) as f32;
    let image_id = doc.add_image(&image);
    let qr_size_mm = 22.0;
    page.image(&image_id, longest_side_px, qr_size_mm, MARGIN_MM, MARGIN_MM);
    page.line(
        MARGIN_MM + qr_size_mm + 4.0,
        MARGIN_MM + qr_size_mm - 6.0,
        BuiltinFont::Helvetica,
        9.0,
        muted_color(),
        &format!("Verification code: {}", stamp.token),
    );
    page.line(
        MARGIN_MM + qr_size_mm + 4.0,
        MARGIN_MM + qr_size_mm - 13.0,
        BuiltinFont::Helvetica,
        9.0,
        muted_color(),
        &format!("Verify at: {}", stamp.url),
    );
    page.line(
        MARGIN_MM + qr_size_mm + 4.0,
        MARGIN_MM + qr_size_mm - 20.0,
        BuiltinFont::Helvetica,
        9.0,
        muted_color(),
        &format!("Issued: {}", stamp.issued_at),
    );

    let doc = doc.with_pages(page.finish());
    Ok(doc.save(&PdfSaveOptions::default(), &mut Vec::new()))
}

/// Renders a small portrait card: the organisation's name, the card's own
/// title, the student's name, any short body text, and the same
/// verification block scaled down to fit. Assumes a short, single-line
/// body -- there's no wrapping or overflow protection, matching this
/// module's "admin-authored, no auto-wrap" scope for a certificate's own
/// body text.
fn render_id_card_pdf(
    organization_name: &str,
    student_name: &str,
    rendered_title: &str,
    rendered_body: &str,
    stamp: &VerificationStamp<'_>,
) -> Result<Vec<u8>, ApiError> {
    let mut doc = PdfDocument::new("ID Card");
    let mut page = CertBuilder::new(ID_CARD_WIDTH_MM, ID_CARD_HEIGHT_MM, ID_CARD_MARGIN_MM);

    let mut y = ID_CARD_HEIGHT_MM - ID_CARD_MARGIN_MM - 4.0;
    page.centered_line(
        y,
        BuiltinFont::HelveticaBold,
        6.5,
        muted_color(),
        &organization_name.to_uppercase(),
    );
    y -= 7.0;
    page.centered_line(
        y,
        BuiltinFont::HelveticaBold,
        8.0,
        heading_color(),
        rendered_title,
    );
    y -= 10.0;
    page.centered_line(
        y,
        BuiltinFont::HelveticaBold,
        10.0,
        heading_color(),
        student_name,
    );
    y -= 8.0;
    for line in rendered_body.lines() {
        page.centered_line(y, BuiltinFont::Helvetica, 6.5, body_color(), line);
        y -= 4.5;
    }

    let qr_png = qr_code_png(stamp.url)?;
    let image = RawImage::decode_from_bytes(&qr_png, &mut Vec::new())
        .map_err(|err| pdf_error("decoding the verification QR code", err))?;
    let longest_side_px = image.width.max(image.height) as f32;
    let image_id = doc.add_image(&image);
    let qr_size_mm = 20.0;
    let qr_x = (ID_CARD_WIDTH_MM - qr_size_mm) / 2.0;
    page.image(
        &image_id,
        longest_side_px,
        qr_size_mm,
        qr_x,
        ID_CARD_MARGIN_MM + 4.0,
    );
    page.centered_line(
        ID_CARD_MARGIN_MM,
        BuiltinFont::Helvetica,
        4.5,
        muted_color(),
        &format!("Verify: {}", stamp.token),
    );

    let doc = doc.with_pages(page.finish());
    Ok(doc.save(&PdfSaveOptions::default(), &mut Vec::new()))
}

async fn certificate_pdf(
    state: &AppState,
    tenant: &Tenant,
    conn: &mut PgConnection,
    student: &Student,
    issuance_id: Uuid,
) -> Result<Response, ApiError> {
    #[derive(sqlx::FromRow)]
    struct IssuanceContent {
        kind: String,
        rendered_title: String,
        rendered_body: String,
    }
    let content: IssuanceContent = sqlx::query_as(
        "SELECT kind, rendered_title, rendered_body FROM certificate_issuances \
         WHERE id = $1 AND student_user_id = $2",
    )
    .bind(issuance_id)
    .bind(student.user_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such certificate".into()))?;

    let (token, issued_at) = issue_certificate_verification(conn, issuance_id).await?;
    let verify_url = format!(
        "{}/v1/verify/certificates/{token}",
        credentials::sign_in_url(state, tenant).await
    );
    let stamp = VerificationStamp {
        url: &verify_url,
        token: &token,
        issued_at: &issued_at,
    };
    let is_id_card = content.kind == "id_card";
    let bytes = if is_id_card {
        render_id_card_pdf(
            &tenant.record.name,
            &student.display_name,
            &content.rendered_title,
            &content.rendered_body,
            &stamp,
        )?
    } else {
        render_certificate_pdf(
            &tenant.record.name,
            &student.display_name,
            &content.rendered_title,
            &content.rendered_body,
            &stamp,
        )?
    };
    let file_name = match content.kind.as_str() {
        "id_card" => "id-card.pdf",
        "offer_letter" => "offer-letter.pdf",
        _ => "certificate.pdf",
    };
    Ok(pdf_response(file_name, &token, bytes))
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}/certificates/{certificate_id}/pdf",
    tag = "certificates",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Student user id"),
        ("certificate_id" = Uuid, Path, description = "Certificate id")
    ),
    responses(
        (status = 200, description = "Certificate PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 403, description = "Missing user.view or student.admit", body = ProblemDetails),
        (status = 404, description = "No such student or certificate", body = ProblemDetails)
    )
)]
async fn student_certificate_pdf(
    State(state): State<AppState>,
    access: Access,
    Path((student_id, certificate_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !can_view(&access, &student_resource(&student)) {
        return Err(forbidden());
    }
    certificate_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        certificate_id,
    )
    .await
}

#[utoipa::path(
    get,
    path = "/v1/me/certificates/{certificate_id}/pdf",
    tag = "certificates",
    security(("bearer" = [])),
    params(("certificate_id" = Uuid, Path, description = "Certificate id")),
    responses(
        (status = 200, description = "Certificate PDF", body = Vec<u8>, content_type = "application/pdf",
            headers(("x-verification-code" = String, description = "The code printed on the document and encoded in its QR"))),
        (status = 404, description = "The signed-in user isn't a student, or has no such certificate", body = ProblemDetails)
    )
)]
async fn my_certificate_pdf(
    State(state): State<AppState>,
    access: Access,
    Path(certificate_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, access.user_id()).await?;
    certificate_pdf(
        &state,
        &access.user.tenant,
        &mut conn,
        &student,
        certificate_id,
    )
    .await
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CertificateVerificationResult {
    pub student_name: String,
    pub rendered_title: String,
    pub rendered_body: String,
    pub issued_at: String,
}

/// Confirms a certificate is genuine, without needing the original file or
/// the student's login -- what the QR code on the document links to.
/// Public and tenant-scoped, like `report_cards.rs`'s own `verify`.
#[utoipa::path(
    get,
    path = "/v1/verify/certificates/{token}",
    tag = "certificates",
    params(("token" = String, Path, description = "The document's printed verification code")),
    responses(
        (status = 200, description = "The document is genuine", body = CertificateVerificationResult),
        (status = 404, description = "No such verification code", body = ProblemDetails)
    )
)]
async fn verify(
    tenant: Tenant,
    Path(token): Path<String>,
) -> Result<Json<CertificateVerificationResult>, ApiError> {
    let hash = Sha256::digest(token.as_bytes()).to_vec();
    let mut conn = tenant.db.acquire().await?;
    #[derive(sqlx::FromRow)]
    struct VerificationRow {
        student_user_id: Uuid,
        rendered_title: String,
        rendered_body: String,
        issued_at: String,
    }
    let record: VerificationRow = sqlx::query_as(
        "SELECT ci.student_user_id, ci.rendered_title, ci.rendered_body, \
         to_json(ci.issued_at) #>> '{}' AS issued_at \
         FROM certificate_verifications cv \
         JOIN certificate_issuances ci ON ci.id = cv.issuance_id \
         WHERE cv.token_hash = $1",
    )
    .bind(&hash)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such verification code".into()))?;

    let student = fetch_student(&mut conn, record.student_user_id).await?;
    Ok(Json(CertificateVerificationResult {
        student_name: student.display_name,
        rendered_title: record.rendered_title,
        rendered_body: record.rendered_body,
        issued_at: record.issued_at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_register_without_a_path_conflict() {
        let _ = routes();
    }

    #[test]
    fn templates_are_validated() {
        assert!(validate_template("Certificate of Achievement", "Awarded to {name}.").is_ok());
        assert!(validate_template("  ", "Body").is_err());
        assert!(validate_template("Title", "  ").is_err());
        assert!(validate_template(&"x".repeat(201), "Body").is_err());
    }

    #[test]
    fn kind_is_validated() {
        assert!(validate_kind("certificate").is_ok());
        assert!(validate_kind("id_card").is_ok());
        assert!(validate_kind("offer_letter").is_ok());
        assert!(validate_kind("poster").is_err());
    }

    #[test]
    fn placeholders_are_substituted() {
        let rendered = render_template(
            "Awarded to {name} by {organization} on {date}.",
            "Zoya Khan",
            "Lahore High School",
            "2026-09-25",
        );
        assert_eq!(
            rendered,
            "Awarded to Zoya Khan by Lahore High School on 2026-09-25."
        );
    }
}
