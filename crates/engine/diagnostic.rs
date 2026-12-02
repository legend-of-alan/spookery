//! One error or warning a loader or pack check can show.
//!
//! `code` is an [`Error`](Code::Error) [`Reason`] or a [`Warning`](Code::Warning).
//! The struct is plain data so a later JSON printer can serialize it as it stands.

use std::fmt;

use serde::{Serialize, Serializer};
use serde_saphyr::Error as YamlError;

use crate::pack_defs::entity;
use crate::pack_defs::expr::FileLocation;
use crate::Reason;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Error(Reason),
    Warning,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::Error(reason) => reason.as_str(),
            Code::Warning => "WARNING",
        }
    }
}

impl Serialize for Code {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

pub(crate) const SAVE_SCHEMA: &str = "save";

struct FoundSchema<'a> {
    line: u32,
    value: &'a str,
}

/// The first `schema` key, with its 1-based line. Comments, blank lines and the `---` that
/// opens a document are skipped.
fn find_schema(text: &str) -> Option<FoundSchema<'_>> {
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" {
            continue;
        }
        let value = unquote(trimmed.strip_prefix("schema:")?.trim());
        if value.is_empty() {
            return None;
        }
        return Some(FoundSchema {
            line: index as u32 + 1,
            value,
        });
    }
    None
}

fn unquote(value: &str) -> &str {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let quote = bytes[0];
        if (quote == b'"' || quote == b'\'') && bytes[bytes.len() - 1] == quote {
            return &value[1..value.len() - 1];
        }
    }
    value
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// Pack-relative path, with `/` on every OS.
    pub file: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    /// Such as `rules[0].when`.
    #[serde(rename = "path")]
    pub key_path: Option<String>,
    pub code: Code,
    pub message: String,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub(crate) fn schema_error(file: &str, message: &str, hint: &str) -> Self {
        Self::error(file, Reason::Schema, message, hint)
    }

    pub(crate) fn error(file: &str, code: Reason, message: &str, hint: &str) -> Self {
        Self::new(file, Code::Error(code), message, hint)
    }

    pub(crate) fn warning(file: &str, message: &str, hint: &str) -> Self {
        Self::new(file, Code::Warning, message, hint)
    }

    /// An empty `hint` leaves `message` alone.
    pub fn new(file: &str, code: Code, message: &str, hint: &str) -> Self {
        let (message, hint) = match hint {
            "" => (message.to_string(), None),
            hint => (format!("{message}; {hint}"), Some(hint.to_string())),
        };
        Self {
            file: file.replace('\\', "/"),
            line: None,
            column: None,
            key_path: None,
            code,
            message,
            hint,
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(self.code, Code::Error(_))
    }

    pub(crate) fn at_line(mut self, line: u32, column: Option<u32>) -> Self {
        self.line = Some(line);
        self.column = column;
        self
    }

    /// At `file_location`, a line and column in the file. No file location leaves it as is.
    pub(crate) fn at_file_location(self, file_location: Option<FileLocation>) -> Self {
        match file_location {
            Some(FileLocation { line, column }) => self.at_line(line, Some(column)),
            None => self,
        }
    }

    pub(crate) fn at_key_path(mut self, key_path: impl Into<String>) -> Self {
        self.key_path = Some(key_path.into());
        self
    }
}

/// `file:line: message (CODE)`, or `file: key_path: message (CODE)` when there is no line.
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.line, self.key_path.as_deref()) {
            (Some(line), _) => write!(f, "{}:{line}", self.file)?,
            (None, Some(key_path)) => write!(f, "{}: {key_path}", self.file)?,
            (None, None) => f.write_str(&self.file)?,
        }
        write!(f, ": {} ({})", self.message, self.code.as_str())
    }
}

pub fn find_reason(diagnostics: &[Diagnostic]) -> Reason {
    diagnostics
        .iter()
        .find_map(|diagnostic| match diagnostic.code {
            Code::Error(reason) => Some(reason),
            Code::Warning => None,
        })
        .unwrap_or(Reason::Schema)
}

/// Line and column of the `nth` match of `needle` in `text`. Both are 1-based.
pub(crate) fn find_nth(text: &str, needle: &str, nth: usize) -> Option<FileLocation> {
    if needle.is_empty() {
        return None;
    }
    let mut seen = 0usize;
    for (index, line) in text.lines().enumerate() {
        let Some(col) = line.find(needle) else {
            continue;
        };
        if seen == nth {
            return Some(FileLocation {
                line: index as u32 + 1,
                column: col as u32 + 1,
            });
        }
        seen += 1;
    }
    None
}

/// Wrong or missing `schema` tag. `None` means the tag is the one this file uses.
pub(crate) fn diagnose_schema_tag(text: &str, expected: &str, file: &str) -> Option<Diagnostic> {
    let hint = format!("write 'schema: {expected}'");
    let Some(found) = find_schema(text) else {
        return Some(
            Diagnostic::schema_error(file, "the schema tag is missing", &hint)
                .at_key_path("schema")
                .at_line(1, Some(1)),
        );
    };
    if found.value == expected {
        return None;
    }
    let message = format!("schema is '{}', which this file does not use", found.value);
    Some(
        Diagnostic::schema_error(file, &message, &hint)
            .at_key_path("schema")
            .at_line(found.line, Some(1)),
    )
}

/// Turns a YAML read error into a `SCHEMA` diagnostic. In a file that holds rule lines, where one
/// key names each condition or effect, a second key is refused in those words. A key with nothing
/// or a single value where a list or map belongs is told to write `[]` or `{}` for an empty one.
pub(crate) fn diagnose_yaml(file: &str, err: &YamlError, holds_rule_lines: bool) -> Diagnostic {
    let err = err.without_snippet();
    let file_location = err.location().and_then(|loc| {
        let line = u32::try_from(loc.line()).ok()?;
        if line == 0 {
            return None;
        }
        let column = u32::try_from(loc.column())
            .ok()
            .filter(|column| *column > 0);
        Some((line, column))
    });
    let (key_path, message, hint) = match err {
        YamlError::SerdeUnknownField { field, .. } => (
            Some(field.clone()),
            format!("unknown field '{field}'"),
            "remove it or spell a field this file allows".to_string(),
        ),
        YamlError::SerdeMissingField { field, .. } => (
            Some((*field).to_string()),
            format!("missing field '{field}'"),
            format!("add '{field}'"),
        ),
        YamlError::SerdeInvalidType {
            unexpected,
            expected,
            ..
        } => (
            None,
            format!("found {unexpected} where a {expected} belongs"),
            format!("rewrite the value as a {expected}"),
        ),
        YamlError::SerdeInvalidValue {
            unexpected,
            expected,
            ..
        } => (
            None,
            format!("value {unexpected} is not allowed"),
            format!("use {expected}"),
        ),
        YamlError::SerdeUnknownVariant {
            variant, expected, ..
        } => (
            Some(variant.clone()),
            format!("unknown '{variant}'"),
            format!("use one of {}", expected.join(", ")),
        ),
        YamlError::ExpectedMappingEndAfterEnumVariantValue { .. }
        | YamlError::Unexpected {
            expected: "mapping end",
            ..
        } => {
            let (message, hint) = if holds_rule_lines {
                (
                    "two keys in one condition or effect",
                    "give each condition or effect its own dash; combine conditions with all:, any: or not:",
                )
            } else {
                ("two keys where one belongs", "keep one of them")
            };
            (None, message.to_string(), hint.to_string())
        }
        YamlError::Unexpected {
            expected: "sequence start",
            ..
        } => (
            None,
            "a list belongs here".to_string(),
            "put each item on its own dash line under the key, or write [] for none".to_string(),
        ),
        YamlError::Unexpected {
            expected: "mapping start",
            ..
        } => (
            None,
            "a map belongs here".to_string(),
            "put each key on its own line under it, or write {} for none".to_string(),
        ),
        YamlError::DuplicateMappingKey { key: Some(key), .. } => (
            Some(key.clone()),
            format!("'{key}' is listed twice"),
            "keep one".to_string(),
        ),
        YamlError::InvalidScalar { ty, .. } => (
            None,
            format!("this value is not a valid {ty}"),
            format!("rewrite it as a {ty}"),
        ),
        YamlError::Message { msg, .. } if msg.ends_with(entity::NOT_AN_ID_MESSAGE) => (
            None,
            msg.clone(),
            "write an actor id, place:<id>, path:<id>, story:<id> or world".to_string(),
        ),
        _ => (
            None,
            "this YAML could not be read".to_string(),
            "fix the syntax at this spot and try again".to_string(),
        ),
    };
    let mut diagnostic = Diagnostic::schema_error(file, &message, &hint);
    if let Some(key_path) = key_path {
        diagnostic = diagnostic.at_key_path(key_path);
    }
    if let Some((line, column)) = file_location {
        diagnostic = diagnostic.at_line(line, column);
    }
    diagnostic
}

pub(crate) fn parse_file<T: serde::de::DeserializeOwned>(
    file: &str,
    text: &str,
    holds_rule_lines: bool,
) -> Result<T, Vec<Diagnostic>> {
    serde_saphyr::from_str(text).map_err(|err| vec![diagnose_yaml(file, &err, holds_rule_lines)])
}

pub(crate) fn parse_tagged<T: serde::de::DeserializeOwned>(
    file: &str,
    text: &str,
    expected: &str,
    holds_rule_lines: bool,
) -> Result<T, Vec<Diagnostic>> {
    if let Some(diagnostic) = diagnose_schema_tag(text, expected, file) {
        return Err(vec![diagnostic]);
    }
    parse_file(file, text, holds_rule_lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diagnostic_serializes_and_prints_the_line_form() {
        let diagnostic = Diagnostic::schema_error(
            "rules/verbs.yaml",
            "rule 'exert' is missing when",
            "add when",
        )
        .at_key_path("rules[0].when")
        .at_line(14, Some(5));
        assert_eq!(
            diagnostic.to_string(),
            "rules/verbs.yaml:14: rule 'exert' is missing when; add when (SCHEMA)"
        );
        let json = serde_json::to_value(&diagnostic).unwrap();
        assert_eq!(json["file"], "rules/verbs.yaml");
        assert_eq!(json["line"], 14);
        assert_eq!(json["column"], 5);
        assert_eq!(json["path"], "rules[0].when");
        assert_eq!(json["code"], "SCHEMA");
        assert!(json["hint"].as_str().unwrap().contains("add when"));
        assert_eq!(find_reason(&[diagnostic]), Reason::Schema);
    }

    #[test]
    fn a_path_is_the_location_when_the_line_is_unknown() {
        let diagnostic = Diagnostic::error(
            "state/save.yaml",
            Reason::PackRevMismatch,
            "pack_rev does not match the pack hash",
            "run spook migrate to bring the save to the pack files",
        )
        .at_key_path("pack_rev");
        assert_eq!(
            diagnostic.to_string(),
            "state/save.yaml: pack_rev: pack_rev does not match the pack hash; run spook migrate to bring the save to the pack files (PACK_REV_MISMATCH)"
        );
    }
}
