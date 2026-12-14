//! Query compilation to SQL, search, record lookup and source statistics.

use chrono::NaiveDate;
use nwq_core::{Attachment, Notice, Query, Source, SourceKind, Term, TextField};
use regex::{Regex, RegexBuilder};
use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params_from_iter};

use crate::{Result, Store, load_attachments};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Date,
    Relevance,
}

#[derive(Debug, Clone, Copy)]
pub struct SearchOptions {
    pub sort: Sort,
    /// `None` = unlimited.
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub published: NaiveDate,
    pub author: Option<String>,
    pub origin: Option<String>,
    pub sources: Vec<SourceRef>,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug)]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    /// Whether results were ordered by relevance.
    pub ranked: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub sources: Vec<SourceRef>,
    pub notice: Notice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceStat {
    pub source: Source,
    pub notices: u64,
    pub latest: Option<NaiveDate>,
}

fn build_regex(p: &str) -> std::result::Result<Regex, regex::Error> {
    RegexBuilder::new(p).case_insensitive(true).build()
}

pub(crate) fn register_regexp(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "regexp",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let re = ctx.get_or_create_aux(0, |v| -> std::result::Result<Regex, regex::Error> {
                // The pattern argument is always bound text; anything else fails to compile.
                build_regex(v.as_str().unwrap_or_default())
            })?;
            Ok(match ctx.get_raw(1).as_str_or_null()? {
                Some(text) => re.is_match(text),
                None => false,
            })
        },
    )
}

fn like(s: &str) -> String {
    format!(
        "%{}%",
        s.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

fn fts(field: TextField, text: &str) -> String {
    let phrase = format!("\"{}\"", text.replace('"', "\"\""));
    match field {
        TextField::Any => phrase,
        TextField::Title => format!("title:{phrase}"),
        TextField::Body => format!("body:{phrase}"),
        TextField::File => format!("files:{phrase}"),
    }
}

fn is_short(text: &str) -> bool {
    text.chars().count() < 3
}

const FILE_EXISTS: &str = "EXISTS (SELECT 1 FROM attachments a WHERE a.notice_id = n.id AND ";
const SOURCE_EXISTS: &str = "EXISTS (SELECT 1 FROM notice_sources ns JOIN sources s ON s.id = ns.source_id WHERE ns.notice_id = n.id AND ";

fn compile(q: &Query, sql: &mut String, params: &mut Vec<Value>) -> Result<()> {
    match q {
        Query::And(xs) if xs.is_empty() => sql.push('1'),
        Query::And(xs) | Query::Or(xs) => {
            let sep = if matches!(q, Query::And(_)) {
                " AND "
            } else {
                " OR "
            };
            sql.push('(');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    sql.push_str(sep);
                }
                compile(x, sql, params)?;
            }
            sql.push(')');
        }
        Query::Not(x) => {
            sql.push_str("NOT (");
            compile(x, sql, params)?;
            sql.push(')');
        }
        Query::Term(t) => compile_term(t, sql, params)?,
    }
    Ok(())
}

fn compile_term(t: &Term, sql: &mut String, params: &mut Vec<Value>) -> Result<()> {
    let text = |s: String| Value::Text(s);
    match t {
        Term::Text { field, text: s } if !is_short(s) => {
            sql.push_str("n.id IN (SELECT rowid FROM notice_fts WHERE notice_fts MATCH ?)");
            params.push(text(fts(*field, s)));
        }
        Term::Text { field, text: s } => match field {
            TextField::Any => {
                sql.push_str(&format!(
                    "(n.title LIKE ? ESCAPE '\\' OR ifnull(n.body,'') LIKE ? ESCAPE '\\' OR {FILE_EXISTS}a.name LIKE ? ESCAPE '\\'))"
                ));
                params.extend([text(like(s)), text(like(s)), text(like(s))]);
            }
            TextField::Title => {
                sql.push_str("n.title LIKE ? ESCAPE '\\'");
                params.push(text(like(s)));
            }
            TextField::Body => {
                sql.push_str("ifnull(n.body,'') LIKE ? ESCAPE '\\'");
                params.push(text(like(s)));
            }
            TextField::File => {
                sql.push_str(&format!("{FILE_EXISTS}a.name LIKE ? ESCAPE '\\')"));
                params.push(text(like(s)));
            }
        },
        Term::Regex { field, pattern } => {
            build_regex(pattern)?;
            match field {
                TextField::Any => {
                    sql.push_str("(regexp(?, n.title) OR regexp(?, n.body))");
                    params.extend([text(pattern.clone()), text(pattern.clone())]);
                }
                TextField::Title => {
                    sql.push_str("regexp(?, n.title)");
                    params.push(text(pattern.clone()));
                }
                TextField::Body => {
                    sql.push_str("regexp(?, n.body)");
                    params.push(text(pattern.clone()));
                }
                TextField::File => {
                    sql.push_str(&format!("{FILE_EXISTS}regexp(?, a.name))"));
                    params.push(text(pattern.clone()));
                }
            }
        }
        Term::Ext(e) => {
            sql.push_str(&format!("{FILE_EXISTS}a.ext = ?)"));
            params.push(text(e.clone()));
        }
        Term::Source(v) => {
            sql.push_str(&format!(
                "{SOURCE_EXISTS}(s.id = ? OR s.name LIKE ? ESCAPE '\\'))"
            ));
            params.extend([text(v.to_ascii_lowercase()), text(like(v))]);
        }
        Term::Kind(k) => {
            sql.push_str(&format!("{SOURCE_EXISTS}s.kind = ?)"));
            params.push(text(k.as_str().to_owned()));
        }
        Term::After(d) => {
            sql.push_str("n.published >= ?");
            params.push(text(d.format("%Y-%m-%d").to_string()));
        }
        Term::Before(d) => {
            sql.push_str("n.published <= ?");
            params.push(text(d.format("%Y-%m-%d").to_string()));
        }
        Term::HasAttachment => {
            sql.push_str("EXISTS (SELECT 1 FROM attachments a WHERE a.notice_id = n.id)");
        }
    }
    Ok(())
}

fn rank_terms(q: &Query, positive: bool, out: &mut Vec<String>) {
    match q {
        Query::And(xs) | Query::Or(xs) => xs.iter().for_each(|x| rank_terms(x, positive, out)),
        Query::Not(x) => rank_terms(x, !positive, out),
        Query::Term(Term::Text { field, text }) if positive && !is_short(text) => {
            out.push(fts(*field, text));
        }
        Query::Term(_) => {}
    }
}

fn load_sources(conn: &Connection, id: i64) -> Result<Vec<SourceRef>> {
    let mut stmt = conn.prepare_cached(
        "SELECT s.id, s.name FROM notice_sources ns JOIN sources s ON s.id = ns.source_id \
         WHERE ns.notice_id = ?1 ORDER BY s.id",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(SourceRef {
            id: r.get(0)?,
            name: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

impl Store {
    pub fn search(&self, query: &Query, opts: &SearchOptions) -> Result<SearchResult> {
        let mut terms = Vec::new();
        rank_terms(query, true, &mut terms);
        let ranked = opts.sort == Sort::Relevance && !terms.is_empty();

        let mut params: Vec<Value> = Vec::new();
        let mut sql = String::from(
            "SELECT n.id, n.url, n.title, n.published, n.author, n.origin FROM notices n",
        );
        if ranked {
            sql.push_str(
                " LEFT JOIN (SELECT rowid AS rid, bm25(notice_fts) AS score FROM notice_fts \
                 WHERE notice_fts MATCH ?) r ON r.rid = n.id",
            );
            params.push(Value::Text(terms.join(" OR ")));
        }
        sql.push_str(" WHERE ");
        compile(query, &mut sql, &mut params)?;
        sql.push_str(" ORDER BY ");
        if ranked {
            sql.push_str("r.score IS NULL, r.score, ");
        }
        sql.push_str("n.published DESC, n.id DESC");
        if let Some(l) = opts.limit {
            sql.push_str(" LIMIT ?");
            params.push(Value::Integer(i64::from(l) + 1));
        }

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(params.iter()), |r| {
            Ok(Hit {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                published: r.get(3)?,
                author: r.get(4)?,
                origin: r.get(5)?,
                sources: Vec::new(),
                attachments: Vec::new(),
            })
        })?;
        let mut hits: Vec<Hit> = rows.collect::<std::result::Result<_, _>>()?;
        let mut truncated = false;
        if let Some(l) = opts.limit
            && hits.len() > l as usize
        {
            hits.pop();
            truncated = true;
        }
        for h in &mut hits {
            h.sources = load_sources(&self.conn, h.id)?;
            h.attachments = load_attachments(&self.conn, h.id)?;
        }
        Ok(SearchResult {
            hits,
            ranked,
            truncated,
        })
    }

    pub fn record(&self, id: i64) -> Result<Option<Record>> {
        let row = self
            .conn
            .query_row(
                "SELECT url,title,published,author,origin,body FROM notices WHERE id = ?1",
                [id],
                |r| {
                    Ok(Notice {
                        url: r.get(0)?,
                        title: r.get(1)?,
                        published: r.get(2)?,
                        author: r.get(3)?,
                        origin: r.get(4)?,
                        body: r.get(5)?,
                        attachments: Vec::new(),
                    })
                },
            )
            .optional()?;
        let Some(mut notice) = row else {
            return Ok(None);
        };
        notice.attachments = load_attachments(&self.conn, id)?;
        let sources = load_sources(&self.conn, id)?;
        Ok(Some(Record {
            id,
            sources,
            notice,
        }))
    }

    pub fn source_stats(&self) -> Result<Vec<SourceStat>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.name, s.kind, s.list_url, count(n.id), max(n.published) \
             FROM sources s LEFT JOIN notice_sources ns ON ns.source_id = s.id \
             LEFT JOIN notices n ON n.id = ns.notice_id \
             GROUP BY s.id \
             ORDER BY CASE s.kind WHEN 'school' THEN 0 WHEN 'department' THEN 1 ELSE 2 END, s.id",
        )?;
        let rows = stmt.query_map([], |r| {
            let kind: String = r.get(2)?;
            let kind = kind.parse::<SourceKind>().map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?;
            let latest: Option<NaiveDate> = r.get(5)?;
            Ok(SourceStat {
                source: Source {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind,
                    list_url: r.get(3)?,
                },
                notices: r.get::<_, i64>(4)?.unsigned_abs(),
                latest,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}
