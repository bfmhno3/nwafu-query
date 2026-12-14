//! Domain model (sources, notices, attachments) and the nwq query language. Pure: no I/O.

mod date;
mod model;

pub use date::{DateError, PartialDate};
pub use model::{Attachment, Notice, Source, SourceKind};
