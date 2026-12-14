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
