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

/// Which locale to render a document's fixed text in. Anything unrecognised
/// falls back to English. To add another locale: add a variant here, wire its
/// code in `parse()` and direction in `is_rtl()`, add an arm to every label
/// function below (never add a `_ =>` catch-all), and add the code to
/// `SUPPORTED_LOCALES` in `platform-api/src/signup.rs` and `web/src/lib/api/signup.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DocumentLocale {
    En,
    Ar,
    Ur,
    Fa,
    Ps,
    Bn,
    Hi,
    Fr,
    Tr,
}

impl DocumentLocale {
    pub(crate) fn parse(locale: &str) -> Self {
        match locale {
            "ar" => Self::Ar,
            "ur" => Self::Ur,
            "fa" => Self::Fa,
            "ps" => Self::Ps,
            "bn" => Self::Bn,
            "hi" => Self::Hi,
            "fr" => Self::Fr,
            "tr" => Self::Tr,
            _ => Self::En,
        }
    }

    pub(crate) fn is_rtl(self) -> bool {
        matches!(self, Self::Ar | Self::Ur | Self::Fa | Self::Ps)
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
        DocumentLocale::Fa => "هنوز نتیجه‌ای منتشر نشده است.",
        DocumentLocale::Ps => "تر اوسه کومې پایلې نه دي خپرې شوې.",
        DocumentLocale::Bn => "এখনও কোনো ফলাফল প্রকাশিত হয়নি।",
        DocumentLocale::Hi => "अभी तक कोई परिणाम प्रकाशित नहीं हुआ है।",
        DocumentLocale::Fr => "Aucun résultat publié pour le moment.",
        DocumentLocale::Tr => "Henüz yayımlanmış sonuç yok.",
    }
}

pub(crate) fn document_title_report_card(locale: DocumentLocale, term_name: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Report Card — {term_name}"),
        DocumentLocale::Ar => format!("بطاقة التقرير — {term_name}"),
        DocumentLocale::Ur => format!("رپورٹ کارڈ — {term_name}"),
        DocumentLocale::Fa => format!("کارنامه — {term_name}"),
        DocumentLocale::Ps => format!("راپور کارت — {term_name}"),
        DocumentLocale::Bn => format!("রিপোর্ট কার্ড — {term_name}"),
        DocumentLocale::Hi => format!("रिपोर्ट कार्ड — {term_name}"),
        DocumentLocale::Fr => format!("Bulletin scolaire — {term_name}"),
        DocumentLocale::Tr => format!("Karne — {term_name}"),
    }
}

pub(crate) fn document_title_transcript(locale: DocumentLocale) -> &'static str {
    match locale {
        DocumentLocale::En => "Academic Transcript",
        DocumentLocale::Ar => "الكشف الأكاديمي",
        DocumentLocale::Ur => "تعلیمی ٹرانسکرپٹ",
        DocumentLocale::Fa => "ریز نمرات تحصیلی",
        DocumentLocale::Ps => "تعلیمي ټرانسکرپټ",
        DocumentLocale::Bn => "একাডেমিক ট্রান্সক্রিপ্ট",
        DocumentLocale::Hi => "शैक्षणिक प्रतिलेख",
        DocumentLocale::Fr => "Relevé de notes",
        DocumentLocale::Tr => "Akademik Transkript",
    }
}

pub(crate) fn student_line(locale: DocumentLocale, name: &str, student_id: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Student: {name} — {student_id}"),
        DocumentLocale::Ar => format!("الطالب: {name} — {student_id}"),
        DocumentLocale::Ur => format!("طالب علم: {name} — {student_id}"),
        DocumentLocale::Fa => format!("دانش‌آموز: {name} — {student_id}"),
        DocumentLocale::Ps => format!("زده‌کوونکی: {name} — {student_id}"),
        DocumentLocale::Bn => format!("শিক্ষার্থী: {name} — {student_id}"),
        DocumentLocale::Hi => format!("छात्र: {name} — {student_id}"),
        DocumentLocale::Fr => format!("Étudiant : {name} — {student_id}"),
        DocumentLocale::Tr => format!("Öğrenci: {name} — {student_id}"),
    }
}

pub(crate) fn term_gpa_line(locale: DocumentLocale, gpa: &str, credit_hours: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Term GPA: {gpa} ({credit_hours} credit hours)"),
        DocumentLocale::Ar => format!("المعدل الفصلي: {gpa} GPA — {credit_hours} cr"),
        DocumentLocale::Ur => format!("ٹرم جی پی اے: {gpa} GPA — {credit_hours} cr"),
        DocumentLocale::Fa => format!("معدل ترم: {gpa} GPA — {credit_hours} cr"),
        DocumentLocale::Ps => format!("د سمستر اوسط: {gpa} GPA — {credit_hours} cr"),
        DocumentLocale::Bn => format!("টার্ম জিপিএ: {gpa} ({credit_hours} ক্রেডিট)"),
        DocumentLocale::Hi => format!("सत्र जीपीए: {gpa} ({credit_hours} क्रेडिट)"),
        DocumentLocale::Fr => format!("Moyenne du trimestre : {gpa} ({credit_hours} crédits)"),
        DocumentLocale::Tr => format!("Dönem Ortalaması: {gpa} ({credit_hours} kredi)"),
    }
}

pub(crate) fn cumulative_gpa_line(locale: DocumentLocale, cgpa: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Cumulative GPA: {cgpa}"),
        DocumentLocale::Ar => format!("المعدل التراكمي: {cgpa} GPA"),
        DocumentLocale::Ur => format!("مجموعی جی پی اے: {cgpa} GPA"),
        DocumentLocale::Fa => format!("معدل کل: {cgpa} GPA"),
        DocumentLocale::Ps => format!("ټولیز اوسط: {cgpa} GPA"),
        DocumentLocale::Bn => format!("মোট জিপিএ: {cgpa}"),
        DocumentLocale::Hi => format!("संचयी जीपीए: {cgpa}"),
        DocumentLocale::Fr => format!("Moyenne cumulée : {cgpa}"),
        DocumentLocale::Tr => format!("Genel Ortalama: {cgpa}"),
    }
}

pub(crate) fn verification_code_line(locale: DocumentLocale, token: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Verification code: {token}"),
        DocumentLocale::Ar => format!("رمز التحقق: {token}"),
        DocumentLocale::Ur => format!("توثیقی کوڈ: {token}"),
        DocumentLocale::Fa => format!("کد تایید: {token}"),
        DocumentLocale::Ps => format!("د تایید کوډ: {token}"),
        DocumentLocale::Bn => format!("যাচাইকরণ কোড: {token}"),
        DocumentLocale::Hi => format!("सत्यापन कोड: {token}"),
        DocumentLocale::Fr => format!("Code de vérification : {token}"),
        DocumentLocale::Tr => format!("Doğrulama kodu: {token}"),
    }
}

pub(crate) fn verify_at_line(locale: DocumentLocale, url: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Verify at: {url}"),
        DocumentLocale::Ar => format!("تحقق من خلال: {url}"),
        DocumentLocale::Ur => format!("یہاں تصدیق کریں: {url}"),
        DocumentLocale::Fa => format!("تایید در: {url}"),
        DocumentLocale::Ps => format!("دلته تایید کړئ: {url}"),
        DocumentLocale::Bn => format!("যাচাই করুন: {url}"),
        DocumentLocale::Hi => format!("सत्यापित करें: {url}"),
        DocumentLocale::Fr => format!("Vérifier sur : {url}"),
        DocumentLocale::Tr => format!("Doğrulama adresi: {url}"),
    }
}

pub(crate) fn issued_line(locale: DocumentLocale, issued_at: &str) -> String {
    match locale {
        DocumentLocale::En => format!("Issued {issued_at}"),
        DocumentLocale::Ar => format!("صدر بتاريخ {issued_at}"),
        DocumentLocale::Ur => format!("اجراء {issued_at}"),
        DocumentLocale::Fa => format!("تاریخ صدور: {issued_at}"),
        DocumentLocale::Ps => format!("د صادرولو نېټه: {issued_at}"),
        DocumentLocale::Bn => format!("প্রকাশিত {issued_at}"),
        DocumentLocale::Hi => format!("जारी तिथि: {issued_at}"),
        DocumentLocale::Fr => format!("Émis le {issued_at}"),
        DocumentLocale::Tr => format!("Düzenlenme tarihi: {issued_at}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrecognised_and_english_locales_both_render_in_english() {
        assert_eq!(DocumentLocale::parse("en"), DocumentLocale::En);
        assert_eq!(DocumentLocale::parse("fa"), DocumentLocale::Fa);
        assert_eq!(DocumentLocale::parse("ps"), DocumentLocale::Ps);
        assert_eq!(DocumentLocale::parse("bn"), DocumentLocale::Bn);
        assert_eq!(DocumentLocale::parse("hi"), DocumentLocale::Hi);
        assert_eq!(DocumentLocale::parse("fr"), DocumentLocale::Fr);
        assert_eq!(DocumentLocale::parse("tr"), DocumentLocale::Tr);
        assert_eq!(DocumentLocale::parse("xx"), DocumentLocale::En);
        assert_eq!(DocumentLocale::parse(""), DocumentLocale::En);
        assert!(!DocumentLocale::En.is_rtl());
        assert!(!DocumentLocale::Bn.is_rtl());
        assert!(!DocumentLocale::Hi.is_rtl());
        assert!(!DocumentLocale::Fr.is_rtl());
        assert!(!DocumentLocale::Tr.is_rtl());
        assert!(DocumentLocale::Ar.is_rtl());
        assert!(DocumentLocale::Ur.is_rtl());
        assert!(DocumentLocale::Fa.is_rtl());
        assert!(DocumentLocale::Ps.is_rtl());
    }

    #[test]
    fn french_and_turkish_labels_are_non_empty_and_distinct_from_english() {
        for locale in [
            DocumentLocale::Fr,
            DocumentLocale::Tr,
            DocumentLocale::Fa,
            DocumentLocale::Ps,
            DocumentLocale::Bn,
            DocumentLocale::Hi,
        ] {
            assert_ne!(no_published_results(locale), no_published_results(DocumentLocale::En));
            assert_ne!(
                document_title_report_card(locale, "Fall 2026"),
                document_title_report_card(DocumentLocale::En, "Fall 2026")
            );
            assert_ne!(
                document_title_transcript(locale),
                document_title_transcript(DocumentLocale::En)
            );
            assert_ne!(
                student_line(locale, "Ali", "S1"),
                student_line(DocumentLocale::En, "Ali", "S1")
            );
            assert_ne!(
                term_gpa_line(locale, "3.5", "15"),
                term_gpa_line(DocumentLocale::En, "3.5", "15")
            );
            assert_ne!(
                cumulative_gpa_line(locale, "3.5"),
                cumulative_gpa_line(DocumentLocale::En, "3.5")
            );
            assert_ne!(
                verification_code_line(locale, "abc"),
                verification_code_line(DocumentLocale::En, "abc")
            );
            assert_ne!(
                verify_at_line(locale, "https://example.com"),
                verify_at_line(DocumentLocale::En, "https://example.com")
            );
            assert_ne!(
                issued_line(locale, "2026-09-22"),
                issued_line(DocumentLocale::En, "2026-09-22")
            );
        }
    }

    #[test]
    fn arabic_and_urdu_templates_never_put_arabic_after_interpolated_data() {
        // pdf_text.rs's logical-to-visual run reversal is only correct for
        // this module's own restricted shape of text: interpolated data
        // must be the *last* run, so no Arabic-script run ever follows the
        // last non-Arabic character in a rendered line -- otherwise the
        // "reverse the whole run sequence" transform stops matching UAX
        // #9's actual rule L2 result. Every templated line here is checked
        // against real interpolated values, in all RTL locales.
        let mut lines = Vec::new();
        for locale in [
            DocumentLocale::Ar,
            DocumentLocale::Ur,
            DocumentLocale::Fa,
            DocumentLocale::Ps,
        ] {
            lines.push(document_title_report_card(locale, "Fall 2026"));
            lines.push(student_line(locale, "Ali Raza", "LHR26BSCS00017"));
            lines.push(term_gpa_line(locale, "3.5", "15"));
            lines.push(cumulative_gpa_line(locale, "3.5"));
            lines.push(verification_code_line(locale, "abc123XYZ"));
            lines.push(verify_at_line(
                locale,
                "https://hps.modernlms.app/v1/verify/abc123",
            ));
            lines.push(issued_line(locale, "2026-09-22T00:00:00Z"));
        }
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
