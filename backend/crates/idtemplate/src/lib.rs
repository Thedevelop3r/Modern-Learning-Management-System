//! Account ID, username and email templates (PLAN.md §8).
//!
//! An organisation defines patterns such as
//!
//! ```text
//! Staff ID:  {ORG}-{DEPT}-{YYYY}-{SEQ:4}   → GHS-SCI-2026-0042
//! Username:  {first}.{last}{n?}            → sara.khan2
//! Email:     {username}@hps.edu.pk         → sara.khan2@hps.edu.pk
//! ```
//!
//! Token names are case-insensitive. This crate only parses and renders; the
//! caller supplies sequence numbers (from a counter row locked in the same
//! transaction, so sequences stay gap-free), conflict suffixes and random
//! characters.
//!
//! Sequences are counted per [`Template::sequence_key`]: the pattern rendered
//! with everything except the sequence, so `{ORG}-{DEPT}-{YYYY}-{SEQ:4}` counts
//! separately per department and restarts every year.

use std::fmt::Write as _;

/// What a template produces; decides which tokens and characters it may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Institutional ID (staff ID, student ID). Upper-case.
    Id,
    /// Login name. Lower-case.
    Username,
    /// Email address. Lower-case.
    Email,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Literal(String),
    Org,
    Campus,
    Department,
    Program,
    Year4,
    Year2,
    Sequence(usize),
    Random(usize),
    First,
    Last,
    FirstInitial,
    LastInitial,
    /// `{n?}`: a number added only when the plain value is taken.
    Suffix,
    Id,
    Username,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("unclosed '{{' in the pattern")]
    Unclosed,
    #[error("unknown token {{{0}}}")]
    UnknownToken(String),
    #[error("{{{0}}} can't be used in this template")]
    TokenNotAllowed(String),
    #[error("the character '{0}' can't be used in this template")]
    InvalidCharacter(char),
    #[error("a pattern can contain {{{0}}} only once")]
    Repeated(&'static str),
    #[error("ID patterns need {{SEQ:n}} or {{RAND:n}} so IDs are unique")]
    NotUnique,
    #[error("email patterns need exactly one '@' with text on both sides")]
    InvalidEmail,
    #[error("sequence and random widths must be 1–{0}")]
    InvalidWidth(usize),
    #[error("{0} is required by the template but not set")]
    MissingValue(&'static str),
    #[error("the name has no letters or digits usable in {0}")]
    UnusableName(&'static str),
    #[error("the generated value is {0} characters; the limit is {1}")]
    TooLong(usize, usize),
    #[error("the generated value is too short")]
    TooShort,
}

const MAX_SEQUENCE_WIDTH: usize = 9;
const MAX_RANDOM_WIDTH: usize = 12;
const MAX_ID_LEN: usize = 64;
const MAX_USERNAME_LEN: usize = 64;
const MIN_USERNAME_LEN: usize = 3;
const MAX_EMAIL_LEN: usize = 254;

/// Values a template is rendered with. Codes are used as given (they are
/// validated upper-case codes); names are reduced to ASCII letters and digits.
#[derive(Debug, Clone, Default)]
pub struct Context<'a> {
    pub org: Option<&'a str>,
    pub campus: Option<&'a str>,
    pub department: Option<&'a str>,
    pub program: Option<&'a str>,
    pub year: i32,
    pub first_name: &'a str,
    pub last_name: &'a str,
    /// The generated ID, for username and email templates.
    pub id: Option<&'a str>,
    /// The generated username, for email templates.
    pub username: Option<&'a str>,
}

/// Per-render choices made by the caller.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// Next value of the counter for [`Template::sequence_key`].
    pub sequence: Option<u64>,
    /// Conflict suffix (2, 3, …). Appended at the end when the pattern has no `{n?}`.
    pub suffix: Option<u32>,
    /// Random characters (letters and digits), at least as many as the pattern needs.
    pub random: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    kind: Kind,
    tokens: Vec<Token>,
}

impl Template {
    pub fn parse(kind: Kind, pattern: &str) -> Result<Self, TemplateError> {
        let mut tokens = Vec::new();
        let mut literal = String::new();
        let mut chars = pattern.trim().chars();
        while let Some(c) = chars.next() {
            if c == '{' {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => name.push(c),
                        None => return Err(TemplateError::Unclosed),
                    }
                }
                if !literal.is_empty() {
                    tokens.push(Token::Literal(std::mem::take(&mut literal)));
                }
                tokens.push(parse_token(&name)?);
            } else {
                if !literal_allowed(kind, c) {
                    return Err(TemplateError::InvalidCharacter(c));
                }
                literal.push(c);
            }
        }
        if !literal.is_empty() {
            tokens.push(Token::Literal(literal));
        }
        let template = Template { kind, tokens };
        template.validate()?;
        Ok(template)
    }

    fn validate(&self) -> Result<(), TemplateError> {
        for token in &self.tokens {
            if !token_allowed(self.kind, token) {
                return Err(TemplateError::TokenNotAllowed(token_name(token)));
            }
        }
        let count = |wanted: fn(&Token) -> bool| self.tokens.iter().filter(|t| wanted(t)).count();
        if count(|t| matches!(t, Token::Sequence(_))) > 1 {
            return Err(TemplateError::Repeated("SEQ"));
        }
        if count(|t| matches!(t, Token::Suffix)) > 1 {
            return Err(TemplateError::Repeated("n?"));
        }
        match self.kind {
            Kind::Id if !self.uses_sequence() && !self.uses_random() => {
                Err(TemplateError::NotUnique)
            }
            Kind::Email => {
                let literals: String = self
                    .tokens
                    .iter()
                    .filter_map(|t| match t {
                        Token::Literal(text) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                let at = self
                    .tokens
                    .iter()
                    .position(|t| matches!(t, Token::Literal(text) if text.contains('@')));
                let valid = literals.matches('@').count() == 1
                    && at.is_some_and(|index| {
                        let Token::Literal(text) = &self.tokens[index] else {
                            return false;
                        };
                        let (before, after) = text.split_once('@').unwrap_or_default();
                        (index > 0 || !before.is_empty())
                            && (index + 1 < self.tokens.len() || !after.is_empty())
                    });
                if valid {
                    Ok(())
                } else {
                    Err(TemplateError::InvalidEmail)
                }
            }
            _ => Ok(()),
        }
    }

    pub fn uses_sequence(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Sequence(_)))
    }

    fn uses_random(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Random(_)))
    }

    /// Random characters one render needs.
    pub fn random_len(&self) -> usize {
        self.tokens
            .iter()
            .map(|t| match t {
                Token::Random(width) => *width,
                _ => 0,
            })
            .sum()
    }

    /// The counter this template's sequence draws from, or `None` without
    /// `{SEQ}`. Everything except the sequence, random and suffix is rendered.
    pub fn sequence_key(&self, context: &Context<'_>) -> Result<Option<String>, TemplateError> {
        if !self.uses_sequence() {
            return Ok(None);
        }
        let mut key = String::new();
        for token in &self.tokens {
            match token {
                Token::Sequence(_) => key.push_str("{SEQ}"),
                Token::Random(_) => key.push_str("{RAND}"),
                Token::Suffix => {}
                other => key.push_str(&self.value(other, context)?),
            }
        }
        Ok(Some(key))
    }

    pub fn render(&self, context: &Context<'_>, inputs: &Inputs) -> Result<String, TemplateError> {
        let mut out = String::new();
        let mut random = inputs.random.chars().filter(char::is_ascii_alphanumeric);
        let mut suffix_written = false;
        // Length of a separator-only literal just written (the `.` in
        // `{first}.{last}`), removed again when the name after it is empty, so
        // a suffix doesn't follow a stray separator (`sara2`, not `sara.2`).
        let mut separator_len = 0;
        for token in &self.tokens {
            let mut written_separator = 0;
            match token {
                Token::Sequence(width) => {
                    let value = inputs.sequence.ok_or(TemplateError::MissingValue("SEQ"))?;
                    let _ = write!(out, "{value:0width$}");
                }
                Token::Random(width) => {
                    for _ in 0..*width {
                        out.push(random.next().ok_or(TemplateError::MissingValue("RAND"))?);
                    }
                }
                Token::Suffix => {
                    suffix_written = true;
                    if let Some(n) = inputs.suffix {
                        let _ = write!(out, "{n}");
                    }
                }
                other => {
                    let value = self.value(other, context)?;
                    let name = matches!(
                        other,
                        Token::First | Token::Last | Token::FirstInitial | Token::LastInitial
                    );
                    if name && value.is_empty() {
                        out.truncate(out.len() - separator_len);
                    }
                    if let Token::Literal(text) = other
                        && !text.is_empty()
                        && text.chars().all(|c| matches!(c, '.' | '-' | '_'))
                    {
                        written_separator = text.len();
                    }
                    out.push_str(&value);
                }
            }
            separator_len = written_separator;
        }
        if let (false, Some(n)) = (suffix_written, inputs.suffix) {
            match self.kind {
                // Keep the suffix in the local part.
                Kind::Email => {
                    if let Some(at) = out.find('@') {
                        out.insert_str(at, &n.to_string());
                    }
                }
                _ => {
                    let _ = write!(out, "{n}");
                }
            }
        }
        self.finish(out)
    }

    fn value(&self, token: &Token, context: &Context<'_>) -> Result<String, TemplateError> {
        let code = |value: Option<&str>, name| {
            value
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .ok_or(TemplateError::MissingValue(name))
        };
        Ok(match token {
            Token::Literal(text) => text.clone(),
            Token::Org => code(context.org, "The organisation code")?,
            Token::Campus => code(context.campus, "A campus")?,
            Token::Department => code(context.department, "A department")?,
            Token::Program => code(context.program, "A program")?,
            Token::Year4 => format!("{:04}", context.year),
            Token::Year2 => format!("{:02}", context.year.rem_euclid(100)),
            Token::First => self.name_part(context.first_name, false)?,
            Token::Last => self.name_part(context.last_name, false)?,
            Token::FirstInitial => self.name_part(context.first_name, true)?,
            Token::LastInitial => self.name_part(context.last_name, true)?,
            Token::Id => code(context.id, "The ID")?,
            Token::Username => code(context.username, "The username")?,
            Token::Sequence(_) | Token::Random(_) | Token::Suffix => String::new(),
        })
    }

    /// Name parts keep ASCII letters and digits. An empty last name renders
    /// as nothing (separators around it are tidied in [`Self::finish`]); an
    /// empty first name can't produce a username.
    fn name_part(&self, name: &str, initial: bool) -> Result<String, TemplateError> {
        let cleaned: String = name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let has_letters = name.chars().any(char::is_alphanumeric);
        if cleaned.is_empty() && has_letters {
            return Err(TemplateError::UnusableName(match self.kind {
                Kind::Id => "IDs",
                Kind::Username => "usernames",
                Kind::Email => "email addresses",
            }));
        }
        Ok(if initial {
            cleaned.chars().take(1).collect()
        } else {
            cleaned
        })
    }

    /// Applies case, tidies separators left by empty name parts and checks length.
    fn finish(&self, value: String) -> Result<String, TemplateError> {
        let value = match self.kind {
            Kind::Id => value.to_ascii_uppercase(),
            Kind::Username => tidy_separators(&value.to_ascii_lowercase()),
            Kind::Email => {
                let lower = value.to_ascii_lowercase();
                match lower.split_once('@') {
                    Some((local, domain)) => format!("{}@{domain}", tidy_separators(local)),
                    None => lower,
                }
            }
        };
        let (min, max) = match self.kind {
            Kind::Id => (1, MAX_ID_LEN),
            Kind::Username => (MIN_USERNAME_LEN, MAX_USERNAME_LEN),
            Kind::Email => (3, MAX_EMAIL_LEN),
        };
        let len = value.chars().count();
        if len > max {
            return Err(TemplateError::TooLong(len, max));
        }
        if len < min || (self.kind == Kind::Email && value.starts_with('@')) {
            return Err(TemplateError::TooShort);
        }
        Ok(value)
    }
}

fn parse_token(name: &str) -> Result<Token, TemplateError> {
    let (head, width) = match name.split_once(':') {
        Some((head, width)) => (head, Some(width)),
        None => (name, None),
    };
    let parse_width = |max: usize| -> Result<usize, TemplateError> {
        width
            .and_then(|w| w.trim().parse::<usize>().ok())
            .filter(|w| (1..=max).contains(w))
            .ok_or(TemplateError::InvalidWidth(max))
    };
    let unknown = || TemplateError::UnknownToken(name.to_owned());
    let token = match head.trim().to_ascii_lowercase().as_str() {
        "seq" => Token::Sequence(parse_width(MAX_SEQUENCE_WIDTH)?),
        "rand" => Token::Random(parse_width(MAX_RANDOM_WIDTH)?),
        _ if width.is_some() => return Err(unknown()),
        "org" => Token::Org,
        "campus" => Token::Campus,
        "dept" => Token::Department,
        "program" => Token::Program,
        "yyyy" => Token::Year4,
        "yy" => Token::Year2,
        "first" => Token::First,
        "last" => Token::Last,
        "f" => Token::FirstInitial,
        "l" => Token::LastInitial,
        "n?" => Token::Suffix,
        "id" => Token::Id,
        "username" => Token::Username,
        _ => return Err(unknown()),
    };
    Ok(token)
}

fn token_name(token: &Token) -> String {
    match token {
        Token::Literal(text) => text.clone(),
        Token::Org => "ORG".into(),
        Token::Campus => "CAMPUS".into(),
        Token::Department => "DEPT".into(),
        Token::Program => "PROGRAM".into(),
        Token::Year4 => "YYYY".into(),
        Token::Year2 => "YY".into(),
        Token::Sequence(width) => format!("SEQ:{width}"),
        Token::Random(width) => format!("RAND:{width}"),
        Token::First => "first".into(),
        Token::Last => "last".into(),
        Token::FirstInitial => "f".into(),
        Token::LastInitial => "l".into(),
        Token::Suffix => "n?".into(),
        Token::Id => "id".into(),
        Token::Username => "username".into(),
    }
}

fn token_allowed(kind: Kind, token: &Token) -> bool {
    use Token::*;
    match kind {
        Kind::Id => matches!(
            token,
            Literal(_)
                | Org
                | Campus
                | Department
                | Program
                | Year4
                | Year2
                | Sequence(_)
                | Random(_)
        ),
        // Conflicts are resolved with `{n?}`; usernames draw no sequence.
        Kind::Username => !matches!(token, Username | Sequence(_)),
        Kind::Email => !matches!(token, Sequence(_)),
    }
}

fn literal_allowed(kind: Kind, c: char) -> bool {
    match kind {
        Kind::Id => c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'),
        Kind::Username => c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'),
        Kind::Email => c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '@'),
    }
}

/// Collapses runs of `.`, `-` and `_` and trims them from both ends, so
/// `{first}.{last}` with no last name gives `sara`, not `sara.`.
fn tidy_separators(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        let separator = matches!(c, '.' | '-' | '_');
        if separator && (out.is_empty() || out.ends_with(['.', '-', '_'])) {
            continue;
        }
        out.push(c);
    }
    out.trim_end_matches(['.', '-', '_']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staff_context() -> Context<'static> {
        Context {
            org: Some("GHS"),
            campus: Some("LHR"),
            department: Some("SCI"),
            program: None,
            year: 2026,
            first_name: "Sara",
            last_name: "Khan",
            id: Some("GHS-SCI-2026-0042"),
            username: Some("sara.khan2"),
        }
    }

    fn render(kind: Kind, pattern: &str, inputs: Inputs) -> Result<String, TemplateError> {
        Template::parse(kind, pattern)?.render(&staff_context(), &inputs)
    }

    #[test]
    fn renders_the_plan_examples() {
        let id = Template::parse(Kind::Id, "{ORG}-{DEPT}-{YYYY}-{SEQ:4}").expect("parse");
        assert_eq!(
            id.sequence_key(&staff_context()).expect("key").as_deref(),
            Some("GHS-SCI-2026-{SEQ}")
        );
        let inputs = Inputs {
            sequence: Some(42),
            ..Inputs::default()
        };
        assert_eq!(
            id.render(&staff_context(), &inputs).expect("render"),
            "GHS-SCI-2026-0042"
        );

        let student = Context {
            campus: Some("LHR"),
            program: Some("BSCS"),
            ..staff_context()
        };
        let student_id = Template::parse(Kind::Id, "{CAMPUS}{YY}{PROGRAM}{SEQ:5}").expect("parse");
        let inputs = Inputs {
            sequence: Some(17),
            ..Inputs::default()
        };
        assert_eq!(
            student_id.render(&student, &inputs).expect("render"),
            "LHR26BSCS00017"
        );

        let suffixed = Inputs {
            suffix: Some(2),
            ..Inputs::default()
        };
        assert_eq!(
            render(Kind::Username, "{first}.{last}{n?}", suffixed).expect("render"),
            "sara.khan2"
        );
        assert_eq!(
            render(
                Kind::Email,
                "{username}@students.hps.edu.pk",
                Inputs::default()
            )
            .expect("render"),
            "sara.khan2@students.hps.edu.pk"
        );
    }

    #[test]
    fn sequences_count_per_scope_and_never_truncate() {
        let id = Template::parse(Kind::Id, "{org}-{dept}-{yyyy}-{seq:2}").expect("parse");
        let arts = Context {
            department: Some("ART"),
            ..staff_context()
        };
        assert_ne!(
            id.sequence_key(&staff_context()).expect("key"),
            id.sequence_key(&arts).expect("key")
        );
        let inputs = Inputs {
            sequence: Some(1234),
            ..Inputs::default()
        };
        assert_eq!(
            id.render(&staff_context(), &inputs).expect("render"),
            "GHS-SCI-2026-1234"
        );
        assert_eq!(
            Template::parse(Kind::Username, "{first}{RAND:3}")
                .expect("parse")
                .sequence_key(&staff_context())
                .expect("key"),
            None
        );
    }

    #[test]
    fn suffixes_and_random_characters() {
        let plain = Inputs {
            suffix: Some(3),
            ..Inputs::default()
        };
        assert_eq!(
            render(Kind::Username, "{f}{last}", plain.clone()).expect("render"),
            "skhan3"
        );
        assert_eq!(
            render(Kind::Email, "{first}.{last}@hps.edu.pk", plain).expect("render"),
            "sara.khan3@hps.edu.pk"
        );
        let random = Inputs {
            random: "x7Q9".into(),
            ..Inputs::default()
        };
        assert_eq!(
            render(Kind::Id, "T-{RAND:4}", random).expect("render"),
            "T-X7Q9"
        );
        assert_eq!(
            render(Kind::Id, "T-{RAND:4}", Inputs::default()),
            Err(TemplateError::MissingValue("RAND"))
        );
    }

    #[test]
    fn names_are_reduced_to_ascii_and_separators_tidied() {
        let template = Template::parse(Kind::Username, "{first}.{last}{n?}").expect("parse");
        let single_name = Context {
            first_name: "Muhammad",
            last_name: "",
            ..staff_context()
        };
        assert_eq!(
            template
                .render(&single_name, &Inputs::default())
                .expect("render"),
            "muhammad"
        );
        let suffixed = Inputs {
            suffix: Some(2),
            ..Inputs::default()
        };
        assert_eq!(
            template.render(&single_name, &suffixed).expect("render"),
            "muhammad2",
            "no separator is left before the suffix"
        );
        let email = Template::parse(Kind::Email, "{first}-{last}.{f}@hps.edu.pk").expect("parse");
        assert_eq!(
            email
                .render(&single_name, &Inputs::default())
                .expect("render"),
            "muhammad.m@hps.edu.pk"
        );
        let hyphenated = Context {
            first_name: "Anne-Marie",
            last_name: "O'Neil",
            ..staff_context()
        };
        assert_eq!(
            template
                .render(&hyphenated, &Inputs::default())
                .expect("render"),
            "annemarie.oneil"
        );
        let urdu = Context {
            first_name: "سارہ",
            last_name: "خان",
            ..staff_context()
        };
        assert_eq!(
            template.render(&urdu, &Inputs::default()),
            Err(TemplateError::UnusableName("usernames"))
        );
    }

    #[test]
    fn rejects_invalid_patterns() {
        use TemplateError::*;
        let cases = [
            (Kind::Id, "{ORG}-{YYYY}", NotUnique),
            (
                Kind::Id,
                "{ORG}-{first}-{SEQ:3}",
                TokenNotAllowed("first".into()),
            ),
            (Kind::Id, "{SEQ:3}{SEQ:2}", Repeated("SEQ")),
            (Kind::Id, "{SEQ:0}", InvalidWidth(MAX_SEQUENCE_WIDTH)),
            (Kind::Id, "{SEQ}", InvalidWidth(MAX_SEQUENCE_WIDTH)),
            (Kind::Id, "{ORG:3}{SEQ:3}", UnknownToken("ORG:3".into())),
            (Kind::Id, "ID {SEQ:3}", InvalidCharacter(' ')),
            (Kind::Id, "{SEQ:3", Unclosed),
            (
                Kind::Username,
                "{first}{planet}",
                UnknownToken("planet".into()),
            ),
            (
                Kind::Username,
                "{username}",
                TokenNotAllowed("username".into()),
            ),
            (
                Kind::Username,
                "{first}{SEQ:2}",
                TokenNotAllowed("SEQ:2".into()),
            ),
            (Kind::Email, "{username}", InvalidEmail),
            (Kind::Email, "{username}@a@b", InvalidEmail),
            (Kind::Email, "@hps.edu.pk", InvalidEmail),
            (Kind::Email, "{username}@", InvalidEmail),
        ];
        for (kind, pattern, expected) in cases {
            assert_eq!(
                Template::parse(kind, pattern),
                Err(expected),
                "{kind:?} {pattern}"
            );
        }
    }

    #[test]
    fn missing_codes_and_lengths_are_reported() {
        let template = Template::parse(Kind::Id, "{CAMPUS}-{SEQ:3}").expect("parse");
        let no_campus = Context {
            campus: None,
            ..staff_context()
        };
        assert_eq!(
            template.sequence_key(&no_campus),
            Err(TemplateError::MissingValue("A campus"))
        );
        assert_eq!(
            render(Kind::Username, "{f}{l}", Inputs::default()),
            Err(TemplateError::TooShort)
        );
    }
}
