//! Domain model (sources, notices, attachments) and the nwq query language. Pure: no I/O.

mod date;
mod model;
mod query;

pub use date::{DateError, PartialDate};
pub use model::{Attachment, KindError, Notice, Source, SourceKind};
pub use query::{Query, QueryError, Term, TextField};
