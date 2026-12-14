//! SQLite index: schema, migrations, upserts, query compilation to SQL.

use std::path::Path;

use nwq_core::{Attachment, Notice, Source};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

mod search;

pub use search::{Hit, Record, SearchOptions, SearchResult, Sort, SourceRef, SourceStat};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("索引 schema 版本 {found} 高于本程序支持的 {supported}，请升级 nwq")]
    SchemaTooNew { found: u32, supported: u32 },
    #[error("无效的正则表达式：{0}")]
    Regex(#[from] regex::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

const V1: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE sources (id TEXT PRIMARY KEY, name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('school','department','college')), list_url TEXT NOT NULL);
CREATE TABLE notices (id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
  published TEXT NOT NULL,
  author TEXT, origin TEXT, body TEXT, fetched_at TEXT NOT NULL);
CREATE INDEX notices_published ON notices(published DESC);
CREATE TABLE notice_sources (notice_id INTEGER NOT NULL REFERENCES notices(id) ON DELETE CASCADE,
  source_id TEXT NOT NULL REFERENCES sources(id), PRIMARY KEY (notice_id, source_id));
CREATE TABLE attachments (notice_id INTEGER NOT NULL REFERENCES notices(id) ON DELETE CASCADE,
  name TEXT NOT NULL, url TEXT NOT NULL, ext TEXT, PRIMARY KEY (notice_id, url));
CREATE VIRTUAL TABLE notice_fts USING fts5(title, body, files, tokenize = 'trigram case_sensitive 0');
";

const MIGRATIONS: &[&str] = &[V1];

fn migrate(conn: &mut Connection) -> Result<()> {
    let current: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if current > SCHEMA_VERSION {
        return Err(StoreError::SchemaTooNew {
            found: current,
            supported: SCHEMA_VERSION,
        });
    }
    let tx = conn.transaction()?;
    for v in current..SCHEMA_VERSION {
        tx.execute_batch(MIGRATIONS[v as usize])?;
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upsert {
    Inserted,
    Updated,
    Unchanged,
}

#[derive(Debug)]
pub struct Status {
    pub schema_version: u32,
    pub built_at: Option<String>,
    pub nwq_version: Option<String>,
    pub since: Option<String>,
    pub sources: u64,
    pub notices: u64,
    pub notices_with_body: u64,
    pub attachments: u64,
}

pub struct Store {
    conn: Connection,
}

fn insert_attachments(tx: &Transaction<'_>, id: i64, atts: &[Attachment]) -> Result<()> {
    let mut stmt = tx.prepare_cached(
        "INSERT OR IGNORE INTO attachments(notice_id,name,url,ext) VALUES (?1,?2,?3,?4)",
    )?;
    for a in atts {
        stmt.execute(params![id, a.name, a.url, a.ext])?;
    }
    Ok(())
}

fn insert_fts(tx: &Transaction<'_>, id: i64, notice: &Notice) -> Result<()> {
    let files = notice
        .attachments
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    tx.execute(
        "INSERT INTO notice_fts(rowid,title,body,files) VALUES (?1,?2,?3,?4)",
        params![id, notice.title, notice.body.as_deref(), files],
    )?;
    Ok(())
}

pub(crate) fn load_attachments(conn: &Connection, id: i64) -> Result<Vec<Attachment>> {
    let mut stmt = conn
        .prepare_cached("SELECT name,url,ext FROM attachments WHERE notice_id=?1 ORDER BY rowid")?;
    let rows = stmt.query_map([id], |r| {
        Ok(Attachment {
            name: r.get(0)?,
            url: r.get(1)?,
            ext: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

impl Store {
    fn init(mut conn: Connection) -> Result<Store> {
        conn.pragma_update(None, "foreign_keys", true)?;
        search::register_regexp(&conn)?;
        migrate(&mut conn)?;
        Ok(Store { conn })
    }

    /// Opens (creating if needed) the index at `path`. Parent directories must exist.
    pub fn open(path: &Path) -> Result<Store> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Upserts catalog sources; never deletes rows.
    pub fn sync_sources(&mut self, sources: &[Source]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO sources(id,name,kind,list_url) VALUES (?1,?2,?3,?4) \
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, kind=excluded.kind, \
                 list_url=excluded.list_url",
            )?;
            for s in sources {
                stmt.execute(params![s.id, s.name, s.kind.as_str(), s.list_url])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn notice_id(&self, url: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT id FROM notices WHERE url = ?1", [url], |r| r.get(0))
            .optional()?)
    }

    pub fn link_source(&self, notice_id: i64, source_id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO notice_sources(notice_id,source_id) VALUES (?1,?2)",
            params![notice_id, source_id],
        )?;
        Ok(())
    }

    pub fn upsert_notice(
        &mut self,
        source_id: &str,
        notice: &Notice,
        fetched_at: &str,
    ) -> Result<Upsert> {
        let tx = self.conn.transaction()?;
        let existing = tx
            .query_row(
                "SELECT id, title, published, author, origin, body FROM notices WHERE url = ?1",
                [&notice.url],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, chrono::NaiveDate>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?;
        let result = match existing {
            None => {
                tx.execute(
                    "INSERT INTO notices(url,title,published,author,origin,body,fetched_at) \
                     VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        notice.url,
                        notice.title,
                        notice.published,
                        notice.author,
                        notice.origin,
                        notice.body,
                        fetched_at
                    ],
                )?;
                let id = tx.last_insert_rowid();
                insert_attachments(&tx, id, &notice.attachments)?;
                insert_fts(&tx, id, notice)?;
                link(&tx, id, source_id)?;
                Upsert::Inserted
            }
            Some((id, title, published, author, origin, body)) => {
                let same = title == notice.title
                    && published == notice.published
                    && author == notice.author
                    && origin == notice.origin
                    && body == notice.body
                    && load_attachments(&tx, id)? == notice.attachments;
                if same {
                    link(&tx, id, source_id)?;
                    Upsert::Unchanged
                } else {
                    tx.execute(
                        "UPDATE notices SET title=?2,published=?3,author=?4,origin=?5,body=?6,\
                         fetched_at=?7 WHERE id=?1",
                        params![
                            id,
                            notice.title,
                            notice.published,
                            notice.author,
                            notice.origin,
                            notice.body,
                            fetched_at
                        ],
                    )?;
                    tx.execute("DELETE FROM attachments WHERE notice_id=?1", [id])?;
                    insert_attachments(&tx, id, &notice.attachments)?;
                    tx.execute("DELETE FROM notice_fts WHERE rowid=?1", [id])?;
                    insert_fts(&tx, id, notice)?;
                    link(&tx, id, source_id)?;
                    Upsert::Updated
                }
            }
        };
        tx.commit()?;
        Ok(result)
    }

    pub fn get_notice(&self, url: &str) -> Result<Option<Notice>> {
        let row = self
            .conn
            .query_row(
                "SELECT id, title, published, author, origin, body FROM notices WHERE url = ?1",
                [url],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        Notice {
                            url: url.to_owned(),
                            title: r.get(1)?,
                            published: r.get(2)?,
                            author: r.get(3)?,
                            origin: r.get(4)?,
                            body: r.get(5)?,
                            attachments: Vec::new(),
                        },
                    ))
                },
            )
            .optional()?;
        match row {
            None => Ok(None),
            Some((id, mut n)) => {
                n.attachments = load_attachments(&self.conn, id)?;
                Ok(Some(n))
            }
        }
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key,value) VALUES (?1,?2) \
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn status(&self) -> Result<Status> {
        let count = |sql: &str| -> Result<u64> {
            Ok(self.conn.query_row(sql, [], |r| r.get::<_, i64>(0))? as u64)
        };
        Ok(Status {
            schema_version: self
                .conn
                .pragma_query_value(None, "user_version", |r| r.get(0))?,
            built_at: self.meta("built_at")?,
            nwq_version: self.meta("nwq_version")?,
            since: self.meta("since")?,
            sources: count("SELECT count(*) FROM sources")?,
            notices: count("SELECT count(*) FROM notices")?,
            notices_with_body: count("SELECT count(*) FROM notices WHERE body IS NOT NULL")?,
            attachments: count("SELECT count(*) FROM attachments")?,
        })
    }
}

fn link(tx: &Transaction<'_>, id: i64, source_id: &str) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO notice_sources(notice_id,source_id) VALUES (?1,?2)",
        params![id, source_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use nwq_core::SourceKind;

    use super::*;

    fn src(id: &str) -> Source {
        Source {
            id: id.into(),
            name: id.into(),
            kind: SourceKind::College,
            list_url: "https://x.nwafu.edu.cn/index.htm".into(),
        }
    }

    fn notice(body: &str) -> Notice {
        Notice {
            url: "https://x.nwafu.edu.cn/a.htm".into(),
            title: "关于申报的通知".into(),
            published: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            author: Some("教务处".into()),
            origin: None,
            body: Some(body.into()),
            attachments: vec![Attachment {
                name: "申请表.docx".into(),
                url: "https://x.nwafu.edu.cn/docs/a.docx".into(),
                ext: Some("docx".into()),
            }],
        }
    }

    fn fts(store: &Store, col: &str, q: &str) -> Vec<i64> {
        let sql = format!("SELECT rowid FROM notice_fts WHERE {col} MATCH ?1");
        let mut stmt = store.conn.prepare(&sql).unwrap();
        stmt.query_map([q], |r| r.get(0))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn fresh_store_is_empty() {
        let s = Store::open_in_memory().unwrap();
        let v: u32 = s
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, 1);
        let st = s.status().unwrap();
        assert_eq!(st.schema_version, 1);
        assert_eq!(
            (st.sources, st.notices, st.notices_with_body, st.attachments),
            (0, 0, 0, 0)
        );
    }

    #[test]
    fn newer_schema_rejected() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            migrate(&mut conn),
            Err(StoreError::SchemaTooNew {
                found: 99,
                supported: 1
            })
        ));
    }

    #[test]
    fn upsert_lifecycle_and_fts() {
        let mut s = Store::open_in_memory().unwrap();
        s.sync_sources(&[src("a")]).unwrap();
        let n = notice("线上提交材料");
        assert_eq!(s.upsert_notice("a", &n, "t1").unwrap(), Upsert::Inserted);
        assert_eq!(s.upsert_notice("a", &n, "t2").unwrap(), Upsert::Unchanged);
        let id = s.notice_id(&n.url).unwrap().unwrap();
        assert_eq!(fts(&s, "notice_fts", "\"线上提交\""), vec![id]);
        assert_eq!(fts(&s, "notice_fts", "\"申请表\""), vec![id]);

        let n2 = notice("现场提交材料");
        assert_eq!(s.upsert_notice("a", &n2, "t3").unwrap(), Upsert::Updated);
        assert!(fts(&s, "notice_fts", "\"线上提交\"").is_empty());
        assert_eq!(fts(&s, "notice_fts", "\"现场提交\""), vec![id]);
        assert_eq!(fts(&s, "notice_fts", "\"申请表\""), vec![id]);
    }

    #[test]
    fn second_source_links() {
        let mut s = Store::open_in_memory().unwrap();
        s.sync_sources(&[src("a"), src("b")]).unwrap();
        let n = notice("x");
        s.upsert_notice("a", &n, "t").unwrap();
        s.upsert_notice("b", &n, "t").unwrap();
        let c: u32 = s
            .conn
            .query_row("SELECT count(*) FROM notice_sources", [], |r| r.get(0))
            .unwrap();
        assert_eq!(c, 2);
    }

    #[test]
    fn get_notice_round_trips() {
        let mut s = Store::open_in_memory().unwrap();
        s.sync_sources(&[src("a")]).unwrap();
        let n = notice("正文");
        s.upsert_notice("a", &n, "t").unwrap();
        assert_eq!(s.get_notice(&n.url).unwrap(), Some(n));
        assert_eq!(s.get_notice("https://nope").unwrap(), None);
    }
}
