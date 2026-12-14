//! Domain types shared by all crates.

use chrono::NaiveDate;
use serde::Deserialize;

/// What kind of site a source is. Matches the `sources.kind` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    School,
    Department,
    College,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::School => "school",
            SourceKind::Department => "department",
            SourceKind::College => "college",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SourceKind::School => "学校",
            SourceKind::Department => "部门",
            SourceKind::College => "学院",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub list_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub url: String,
    /// Lowercase, without the dot.
    pub ext: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub url: String,
    pub title: String,
    pub published: NaiveDate,
    pub author: Option<String>,
    pub origin: Option<String>,
    pub body: Option<String>,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, thiserror::Error)]
#[error("未知类型 {0:?}，应为 school、department、college 或 学校、部门、学院")]
pub struct KindError(pub String);

impl std::str::FromStr for SourceKind {
    type Err = KindError;

    fn from_str(s: &str) -> Result<Self, KindError> {
        if s.eq_ignore_ascii_case("school") || s == "学校" {
            Ok(SourceKind::School)
        } else if s.eq_ignore_ascii_case("department") || s == "部门" {
            Ok(SourceKind::Department)
        } else if s.eq_ignore_ascii_case("college") || s == "学院" {
            Ok(SourceKind::College)
        } else {
            Err(KindError(s.to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kind_spellings() {
        for (s, k) in [
            ("school", SourceKind::School),
            ("学校", SourceKind::School),
            ("department", SourceKind::Department),
            ("部门", SourceKind::Department),
            ("college", SourceKind::College),
            ("College", SourceKind::College),
            ("学院", SourceKind::College),
        ] {
            assert_eq!(s.parse::<SourceKind>().unwrap(), k);
        }
        assert!("uni".parse::<SourceKind>().is_err());
    }

    #[test]
    fn labels() {
        assert_eq!(SourceKind::College.label(), "学院");
    }
}
