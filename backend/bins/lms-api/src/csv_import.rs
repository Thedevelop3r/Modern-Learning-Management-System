//! Shared pieces of CSV imports (PLAN.md §4): reading spreadsheet CSV with
//! editor line numbers, organisation codes, temporary passwords hashed in
//! parallel, and turning row failures into report messages.
//!
//! Imports create each row in a savepoint inside one transaction and roll
//! everything back on a dry run or any failed row, so previews match the
//! import and sequences stay gap-free. They run within the request and are
//! capped at [`MAX_ROWS`]; larger files become background jobs later.

use std::collections::HashMap;
use std::sync::Arc;

use mlms_http_common::ApiError;
use sqlx::PgConnection;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::accounts;

pub const MAX_ROWS: usize = 500;

/// Stored for accounts of a dry run, which is always rolled back.
const DRY_RUN_HASH: &str = "dry-run";

/// A data row: where it starts in the file and its non-empty values.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub line: usize,
    values: HashMap<&'static str, String>,
}

impl Record {
    pub fn get(&self, column: &str) -> Option<&str> {
        self.values.get(column).map(String::as_str)
    }

    /// The value, or an empty string.
    pub fn text(&self, column: &str) -> &str {
        self.get(column).unwrap_or_default()
    }
}

/// Reads CSV with a header row. Header names are case-insensitive and may
/// use spaces or hyphens for underscores; each must be one of `columns`, and
/// `required` must be among them. Values are trimmed; blank lines are skipped.
pub fn parse(
    body: &str,
    columns: &[&'static str],
    required: &'static str,
) -> Result<Vec<Record>, ApiError> {
    let invalid = |message: String| ApiError::Unprocessable(message);
    let csv_error = |err: csv::Error| invalid(format!("The file isn't valid CSV: {err}"));

    // Spreadsheet exports often start with a byte order mark.
    let body = body.strip_prefix('\u{feff}').unwrap_or(body);
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(body.as_bytes());

    let mut header: Vec<&'static str> = Vec::new();
    for name in reader.headers().map_err(csv_error)? {
        let name = name.to_ascii_lowercase().replace([' ', '-'], "_");
        let Some(column) = columns.iter().find(|column| **column == name) else {
            return Err(invalid(format!(
                "Unknown column \"{name}\"; columns are {}",
                columns.join(", ")
            )));
        };
        if header.contains(column) {
            return Err(invalid(format!("The column \"{name}\" appears twice")));
        }
        header.push(column);
    }
    if !header.contains(&required) {
        return Err(invalid(format!("The file needs a {required} column")));
    }

    // Line numbers as an editor shows them: newlines before the record's first
    // byte, whatever the terminator, including breaks inside quoted fields.
    let bytes = body.as_bytes();
    let mut counted_to = 0;
    let mut line = 1;
    let mut records = Vec::new();
    for record in reader.records() {
        let record = record.map_err(csv_error)?;
        let mut start = record
            .position()
            .and_then(|position| usize::try_from(position.byte()).ok())
            .unwrap_or(counted_to)
            .clamp(counted_to, bytes.len());
        // With CRLF endings the offset can point at the previous line's `\n`;
        // the record itself starts after the line break.
        while bytes
            .get(start)
            .is_some_and(|byte| matches!(byte, b'\r' | b'\n'))
        {
            start += 1;
        }
        line += bytes[counted_to..start]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        counted_to = start;

        if record.iter().all(str::is_empty) {
            continue;
        }
        if records.len() == MAX_ROWS {
            return Err(invalid(format!("Import at most {MAX_ROWS} rows at a time")));
        }
        let values = header
            .iter()
            .zip(record.iter())
            .filter(|(_, value)| !value.is_empty())
            .map(|(column, value)| (*column, value.to_owned()))
            .collect();
        records.push(Record { line, values });
    }
    if records.is_empty() {
        return Err(invalid("The file has no rows".into()));
    }
    Ok(records)
}

/// `yes`/`no` style values; empty means no.
pub fn parse_flag(value: Option<&str>) -> Option<bool> {
    match value.map(str::to_ascii_lowercase).as_deref() {
        None | Some("no" | "n" | "false" | "0") => Some(false),
        Some("yes" | "y" | "true" | "1") => Some(true),
        Some(_) => None,
    }
}

/// Campus, department and program codes of the organisation.
pub struct Units {
    campuses: HashMap<String, Uuid>,
    departments: HashMap<String, Uuid>,
    programs: HashMap<String, Uuid>,
}

impl Units {
    pub async fn load(conn: &mut PgConnection) -> Result<Self, ApiError> {
        let codes = |sql: &'static str| sqlx::query_as::<_, (String, Uuid)>(sql);
        let campuses = codes("SELECT code, id FROM campuses")
            .fetch_all(&mut *conn)
            .await?;
        let departments = codes("SELECT code, id FROM departments")
            .fetch_all(&mut *conn)
            .await?;
        let programs = codes("SELECT code, id FROM programs")
            .fetch_all(&mut *conn)
            .await?;
        Ok(Self {
            campuses: campuses.into_iter().collect(),
            departments: departments.into_iter().collect(),
            programs: programs.into_iter().collect(),
        })
    }

    #[cfg(test)]
    pub(crate) fn from_codes(
        campuses: &[(&str, Uuid)],
        departments: &[(&str, Uuid)],
        programs: &[(&str, Uuid)],
    ) -> Self {
        let map = |codes: &[(&str, Uuid)]| {
            codes
                .iter()
                .map(|(code, id)| ((*code).to_owned(), *id))
                .collect()
        };
        Self {
            campuses: map(campuses),
            departments: map(departments),
            programs: map(programs),
        }
    }

    fn find(codes: &HashMap<String, Uuid>, kind: &str, code: &str) -> Result<Uuid, String> {
        codes
            .get(&code.to_ascii_uppercase())
            .copied()
            .ok_or_else(|| format!("No {kind} with code {code}"))
    }

    pub fn campus(&self, code: &str) -> Result<Uuid, String> {
        Self::find(&self.campuses, "campus", code)
    }

    pub fn department(&self, code: &str) -> Result<Uuid, String> {
        Self::find(&self.departments, "department", code)
    }

    pub fn program(&self, code: &str) -> Result<Uuid, String> {
        Self::find(&self.programs, "program", code)
    }
}

/// Looks up an optional code, recording a failure in `errors`.
pub fn lookup(
    code: Option<&str>,
    find: impl Fn(&str) -> Result<Uuid, String>,
    errors: &mut Vec<String>,
) -> Option<Uuid> {
    code.and_then(|code| find(code).map_err(|err| errors.push(err)).ok())
}

/// A row's problem as a report message; internal failures abort the import.
pub fn row_message(err: ApiError) -> Result<String, ApiError> {
    match err {
        ApiError::BadRequest(message)
        | ApiError::Unprocessable(message)
        | ApiError::Forbidden(message)
        | ApiError::NotFound(message)
        | ApiError::Conflict(message) => Ok(message),
        other => Err(other),
    }
}

/// Temporary passwords for the accounts an import creates.
pub enum Passwords {
    DryRun,
    Prepared(std::vec::IntoIter<(String, String)>),
}

impl Passwords {
    /// Hashes up to `count` passwords before the import's transaction opens.
    /// A dry run is discarded, so it skips hashing.
    pub async fn prepare(dry_run: bool, count: usize) -> Result<Self, ApiError> {
        if dry_run {
            return Ok(Passwords::DryRun);
        }
        Ok(Passwords::Prepared(
            hash_passwords(count).await?.into_iter(),
        ))
    }

    /// The next password (`None` in a dry run) and the hash to store.
    pub fn take(&mut self) -> Result<(Option<String>, String), ApiError> {
        match self {
            Passwords::DryRun => Ok((None, DRY_RUN_HASH.to_owned())),
            Passwords::Prepared(passwords) => passwords
                .next()
                .map(|(password, hash)| (Some(password), hash))
                .ok_or_else(|| {
                    ApiError::Internal(anyhow::anyhow!("an import ran out of prepared passwords"))
                }),
        }
    }
}

/// Temporary passwords and their hashes, computed on at most one blocking
/// thread per CPU (Argon2 uses a lot of memory per hash).
async fn hash_passwords(count: usize) -> Result<Vec<(String, String)>, ApiError> {
    let permits = Arc::new(Semaphore::new(
        std::thread::available_parallelism().map_or(2, usize::from),
    ));
    let mut tasks = JoinSet::new();
    for index in 0..count {
        let permits = Arc::clone(&permits);
        tasks.spawn(async move {
            let _permit = permits.acquire_owned().await.map_err(anyhow::Error::from)?;
            let password = accounts::temporary_password();
            let hash = accounts::hash_password(password.clone()).await?;
            Ok::<_, ApiError>((index, password, hash))
        });
    }
    let mut passwords = vec![(String::new(), String::new()); count];
    while let Some(joined) = tasks.join_next().await {
        let (index, password, hash) = joined.map_err(anyhow::Error::from)??;
        passwords[index] = (password, hash);
    }
    Ok(passwords)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLUMNS: &[&str] = &["first_name", "last_name", "roles"];

    fn record(line: usize, values: &[(&'static str, &str)]) -> Record {
        Record {
            line,
            values: values
                .iter()
                .map(|(column, value)| (*column, (*value).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn reads_spreadsheet_csv() {
        let rows = parse(
            "\u{feff}First Name,Last-Name,roles\r\n\
             \"Khan, Sara\", ,teacher\r\n\
             \r\n\
             ,,\r\n\
             Ali,\"Raza \"\"Jr\"\"\",\r\n",
            COLUMNS,
            "first_name",
        )
        .expect("parse");
        assert_eq!(
            rows,
            vec![
                record(2, &[("first_name", "Khan, Sara"), ("roles", "teacher")]),
                record(5, &[("first_name", "Ali"), ("last_name", "Raza \"Jr\"")]),
            ]
        );
        assert_eq!(rows[0].text("last_name"), "");

        // Unix line endings, and a quoted field spanning two lines.
        let lines: Vec<usize> = parse(
            "first_name,last_name\nSara,\"Khan\nJr\"\nAli,\n",
            COLUMNS,
            "first_name",
        )
        .expect("parse")
        .iter()
        .map(|row| row.line)
        .collect();
        assert_eq!(lines, [2, 4]);
    }

    #[test]
    fn rejects_unusable_files() {
        let too_many = format!("first_name\n{}", "Sara\n".repeat(MAX_ROWS + 1));
        for body in [
            "name\nSara\n",
            "last_name\nKhan\n",
            "first_name,First Name\nSara,Sara\n",
            "first_name\n",
            "first_name,last_name\nSara\n",
            too_many.as_str(),
        ] {
            assert!(
                matches!(
                    parse(body, COLUMNS, "first_name"),
                    Err(ApiError::Unprocessable(_))
                ),
                "{body:.40}"
            );
        }
    }

    #[test]
    fn reads_flags() {
        assert_eq!(parse_flag(None), Some(false));
        assert_eq!(parse_flag(Some("Yes")), Some(true));
        assert_eq!(parse_flag(Some("0")), Some(false));
        assert_eq!(parse_flag(Some("maybe")), None);
    }

    #[test]
    fn looks_up_codes_case_insensitively() {
        let units = Units {
            campuses: [("MAIN".to_owned(), Uuid::nil())].into_iter().collect(),
            departments: HashMap::new(),
            programs: [("GR5".to_owned(), Uuid::max())].into_iter().collect(),
        };
        let mut errors = Vec::new();
        assert_eq!(
            lookup(Some("main"), |c| units.campus(c), &mut errors),
            Some(Uuid::nil())
        );
        assert_eq!(
            lookup(Some("gr5"), |c| units.program(c), &mut errors),
            Some(Uuid::max())
        );
        assert_eq!(lookup(None, |c| units.department(c), &mut errors), None);
        assert_eq!(
            lookup(Some("SCI"), |c| units.department(c), &mut errors),
            None
        );
        assert_eq!(errors, ["No department with code SCI"]);
    }
}
