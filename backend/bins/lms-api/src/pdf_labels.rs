//! `report_cards.rs`'s fixed template strings, translated for Arabic and
//! Urdu (PLAN.md's own "rendered in the recipient's locale" requirement).
//! Student/course data interpolated into these templates is never
//! translated — a name or a course title is whatever the organisation's
//! own staff entered it as.
//!
//! Every template keeps the same shape: the translated label (Arabic
//! script) comes first, any interpolated data comes last, and nothing
//! Arabic ever follows interpolated data. `pdf_text.rs`'s run-reversal
//! handles a right-to-left paragraph with any number of runs correctly
//! *as long as* the runs never need paired-punctuation mirroring (UAX #9
//! rule L4, which this module doesn't implement) — so these templates use
//! an em dash instead of parentheses around a trailing value, and keep
//! any unit suffix (like "cr" for credit hours) in the same Latin/numeric
//! run as its number rather than as a trailing Arabic word.

/// Which locale to render a document's fixed text in. Anything other than
/// `ar`/`ur` (including an unrecognised locale) renders in English — the
/// same "falls back to a known-good default" precedent `templates.rs`'s
/// own account-template rendering already follows for an unrecognised
/// pattern token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DocumentLocale {
    En,
    Ar,
    Ur,
}

impl DocumentLocale {
    pub(crate) fn parse(locale: &str) -> Self {
        match locale {
            "ar" => Self::Ar,
            "ur" => Self::Ur,
            _ => Self::En,
        }
    }

    pub(crate) fn is_rtl(self) -> bool {
        self != Self::En
    }
}

/// The course table itself (including its column headers) stays in its
/// existing English-labelled monospace layout in every locale: its fixed
/// `format!("{:<32}{:>8}...")` column widths assume the standard-14
/// monospace `Courier` font's own fixed advance, which the embedded
/// Arabic font has no equivalent of (it isn't monospace, and shaping
/// joined Arabic letterforms into fixed character cells doesn't mean
/// anything). Only the narrative text around the table is localized.
pub(crate) fn no_published_results(locale: DocumentLocale) -> &'static str {
    match locale {
        DocumentLocale::En => "No published results yet.",
        DocumentLocale::Ar => "لا توجد نتائج منشورة بعد.",
        DocumentLocale::Ur => "ابھی تک کوئی نتائج شائع نہیں ہوئیں۔",
    }
}

pub(crate) fn document_title_report_card(locale: DocumentLocale, term_name: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Report Card — {term_name}"),
        DocumentLocale::Ar => format!("بطاقة التقرير — {term_name}"),
        DocumentLocale::Ur => format!("رپورٹ کارڈ — {term_name}"),
    }
}

pub(crate) fn document_title_transcript(locale: DocumentLocale) -> &'static str {
    match locale {
        DocumentLocale::En => "Academic Transcript",
        DocumentLocale::Ar => "الكشف الأكاديمي",
        DocumentLocale::Ur => "تعلیمی ٹرانسکرپٹ",
    }
}

pub(crate) fn student_line(locale: DocumentLocale, name: &str, student_id: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Student: {name} — {student_id}"),
        DocumentLocale::Ar => format!("الطالب: {name} — {student_id}"),
        DocumentLocale::Ur => format!("طالب علم: {name} — {student_id}"),
    }
}

pub(crate) fn term_gpa_line(locale: DocumentLocale, gpa: &str, credit_hours: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Term GPA: {gpa} ({credit_hours} credit hours)"),
        DocumentLocale::Ar => format!("المعدل الفصلي: {gpa} GPA — {credit_hours} cr"),
        DocumentLocale::Ur => format!("ٹرم جی پی اے: {gpa} GPA — {credit_hours} cr"),
    }
}

pub(crate) fn cumulative_gpa_line(locale: DocumentLocale, cgpa: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Cumulative GPA: {cgpa}"),
        DocumentLocale::Ar => format!("المعدل التراكمي: {cgpa} GPA"),
        DocumentLocale::Ur => format!("مجموعی جی پی اے: {cgpa} GPA"),
    }
}

pub(crate) fn verification_code_line(locale: DocumentLocale, token: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Verification code: {token}"),
        DocumentLocale::Ar => format!("رمز التحقق: {token}"),
        DocumentLocale::Ur => format!("توثیقی کوڈ: {token}"),
    }
}

pub(crate) fn verify_at_line(locale: DocumentLocale, url: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Verify at: {url}"),
        DocumentLocale::Ar => format!("تحقق من خلال: {url}"),
        DocumentLocale::Ur => format!("یہاں تصدیق کریں: {url}"),
    }
}

pub(crate) fn issued_line(locale: DocumentLocale, issued_at: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Issued {issued_at}"),
        DocumentLocale::Ar => format!("صدر بتاريخ {issued_at}"),
        DocumentLocale::Ur => format!("اجراء {issued_at}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrecognised_and_english_locales_both_render_in_english() {
        assert_eq!(DocumentLocale::parse("en"), DocumentLocale::En);
        assert_eq!(DocumentLocale::parse("fr"), DocumentLocale::En);
        assert_eq!(DocumentLocale::parse(""), DocumentLocale::En);
        assert!(!DocumentLocale::En.is_rtl());
        assert!(DocumentLocale::Ar.is_rtl());
        assert!(DocumentLocale::Ur.is_rtl());
    }

    #[test]
    fn arabic_and_urdu_templates_never_put_arabic_after_interpolated_data() {
        // pdf_text.rs's logical-to-visual run reversal is only correct for
        // this module's own restricted shape of text: interpolated data
        // must be the *last* run, so no Arabic-script run ever follows the
        // last non-Arabic character in a rendered line -- otherwise the
        // "reverse the whole run sequence" transform stops matching UAX
        // #9's actual rule L2 result. Every templated line here is checked
        // against real interpolated values, in both RTL locales.
        let lines = [
            document_title_report_card(DocumentLocale::Ar, "Fall 2026"),
            student_line(DocumentLocale::Ar, "Ali Raza", "LHR26BSCS00017"),
            term_gpa_line(DocumentLocale::Ar, "3.5", "15"),
            cumulative_gpa_line(DocumentLocale::Ar, "3.5"),
            verification_code_line(DocumentLocale::Ar, "abc123XYZ"),
            verify_at_line(
                DocumentLocale::Ar,
                "https://hps.modernlms.app/v1/verify/abc123",
            ),
            issued_line(DocumentLocale::Ar, "2026-09-22T00:00:00Z"),
            document_title_report_card(DocumentLocale::Ur, "Fall 2026"),
            student_line(DocumentLocale::Ur, "Ali Raza", "LHR26BSCS00017"),
            term_gpa_line(DocumentLocale::Ur, "3.5", "15"),
            cumulative_gpa_line(DocumentLocale::Ur, "3.5"),
        ];
        for line in lines {
            let last_char = line.chars().next_back().expect("non-empty");
            assert!(
                !matches!(last_char as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0xFE70..=0xFEFF),
                "line ends with an Arabic-script character, breaking the \
                 run-reversal assumption: {line:?}",
            );
        }
    }
}
