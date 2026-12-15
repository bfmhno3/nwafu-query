//! Incremental crawler: walks list pages newest-first and stores new or changed notices.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{NaiveDate, SecondsFormat, Utc};
use futures_util::StreamExt;
use futures_util::stream;
use nwq_core::{Notice, Source};
use nwq_store::{Store, Upsert};

use crate::catalog::{Catalog, Rules, SourceSpec};
use crate::fetch::{Fetch, FetchError};
use crate::{CrawlError, parse, urls};

/// Sources crawled concurrently. Per-host politeness is enforced by the fetcher.
const CONCURRENCY: usize = 8;

pub struct CrawlOptions {
    /// Ignore the incremental stop rule and refetch everything in the window.
    pub full: bool,
    /// Only notices published on or after this date are stored.
    pub since: NaiveDate,
    pub max_pages: Option<u32>,
}

#[derive(Debug, Default, Clone)]
pub struct SourceReport {
    pub id: String,
    pub added: u32,
    pub updated: u32,
    pub failed: u32,
    pub error: Option<String>,
}

pub enum Event<'a> {
    Page {
        source: &'a str,
        page: u32,
        items: usize,
    },
    Warn {
        source: &'a str,
        message: String,
    },
}

fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Crawls `selected` sources concurrently; reports come back in selection order.
/// Per-source failures land in the report; only store setup failures are fatal.
pub async fn crawl<F: Fetch>(
    fetcher: &F,
    store: &Mutex<Store>,
    catalog: &Catalog,
    selected: &[&SourceSpec],
    opts: &CrawlOptions,
    on_event: &dyn Fn(Event<'_>),
) -> Result<Vec<SourceReport>, CrawlError> {
    let all: Vec<Source> = catalog.specs().iter().map(|s| s.source.clone()).collect();
    lock(store).sync_sources(&all)?;
    let list_hosts: HashSet<String> = catalog
        .specs()
        .iter()
        .filter_map(|s| s.list_url().host_str().map(str::to_owned))
        .collect();
    let list_hosts = &list_hosts;
    let mut detail_rules: HashMap<String, &Rules> = HashMap::new();
    for s in catalog.specs() {
        if let Some(h) = s.list_url().host_str() {
            detail_rules.entry(h.to_owned()).or_insert(s.rules());
        }
    }
    let detail_rules = &detail_rules;

    let mut results: Vec<(usize, SourceReport)> = stream::iter(selected.iter().enumerate())
        .map(|(i, spec)| async move {
            let mut report = SourceReport {
                id: spec.source.id.clone(),
                ..SourceReport::default()
            };
            let cx = Ctx {
                fetcher,
                store,
                spec,
                list_hosts,
                detail_rules,
                opts,
                on_event,
            };
            if let Err(e) = crawl_source(&cx, &mut report).await {
                report.error = Some(e.to_string());
            }
            (i, report)
        })
        .buffer_unordered(CONCURRENCY)
        .collect()
        .await;
    results.sort_by_key(|(i, _)| *i);
    Ok(results.into_iter().map(|(_, r)| r).collect())
}

struct Ctx<'a, F> {
    fetcher: &'a F,
    store: &'a Mutex<Store>,
    spec: &'a SourceSpec,
    list_hosts: &'a HashSet<String>,
    /// Detail-page rules by host: the first source listed on that host wins.
    detail_rules: &'a HashMap<String, &'a Rules>,
    opts: &'a CrawlOptions,
    on_event: &'a dyn Fn(Event<'_>),
}

/// Head pass from page 0 (newest first); sources with `tail = true` then walk the
/// archive backwards from the last page until a page falls entirely outside the window.
async fn crawl_source<F: Fetch>(
    cx: &Ctx<'_, F>,
    report: &mut SourceReport,
) -> Result<(), CrawlError> {
    let mut fetched = 0;
    let mut last_page = None;
    walk(cx, report, 0.., &mut fetched, &mut last_page).await?;
    if cx.spec.rules().tail
        && let Some(last) = last_page
    {
        let pages = (fetched..=last).rev();
        walk(cx, report, pages, &mut fetched, &mut last_page).await?;
    }
    Ok(())
}

/// Walks list pages in the given order (0-based offsets) until a stop rule fires.
/// `fetched` counts list pages fetched so far (shared with `--max-pages`);
/// `last_page` is filled from page 0's pager when the source has a tail.
async fn walk<F: Fetch>(
    cx: &Ctx<'_, F>,
    report: &mut SourceReport,
    pages: impl Iterator<Item = u32>,
    fetched: &mut u32,
    last_page: &mut Option<u32>,
) -> Result<(), CrawlError> {
    let Ctx {
        fetcher,
        store,
        spec,
        list_hosts,
        detail_rules,
        opts,
        on_event,
    } = *cx;
    let source_id = spec.source.id.as_str();
    let rules = spec.rules();
    let warn = |message: String| {
        on_event(Event::Warn {
            source: source_id,
            message,
        })
    };

    for page in pages {
        if opts.max_pages.is_some_and(|m| *fetched >= m) {
            break;
        }
        let Some(url) = urls::page_url(spec.list_url(), rules.page_pattern(), page) else {
            break;
        };
        let html = match fetcher.get(&url).await {
            Ok(html) => html,
            Err(FetchError::Status(400..=499)) if page > 0 => break,
            Err(source) => {
                return Err(CrawlError::Fetch {
                    url: url.to_string(),
                    source,
                });
            }
        };
        *fetched += 1;
        if page == 0 && rules.tail {
            *last_page = parse::last_page(&html, rules);
        }
        let items = parse::list(&html, &url, rules);
        on_event(Event::Page {
            source: source_id,
            page: page + 1,
            items: items.len(),
        });
        if items.is_empty() {
            if page == 0 {
                return Err(CrawlError::EmptyFirstPage {
                    url: url.to_string(),
                });
            }
            break;
        }
        let in_window: Vec<_> = items
            .into_iter()
            .filter(|i| i.published >= opts.since)
            .collect();
        if in_window.is_empty() {
            break;
        }

        let mut all_known = true;
        for item in in_window {
            let known = lock(store).notice_id(item.url.as_str())?;
            if let Some(id) = known
                && !opts.full
            {
                lock(store).link_source(id, source_id)?;
                continue;
            }
            if known.is_none() {
                all_known = false;
            }
            let mut notice = Notice {
                url: item.url.to_string(),
                title: item.title,
                published: item.published,
                author: None,
                origin: None,
                body: None,
                attachments: Vec::new(),
            };
            if let Some(att) = parse::file_attachment(&item.url, &notice.title) {
                notice.attachments = vec![att];
            } else if urls::has_detail(&item.url, list_hosts) {
                match fetcher.get(&item.url).await {
                    Ok(html) => {
                        let detail_rules = item
                            .url
                            .host_str()
                            .and_then(|h| detail_rules.get(h))
                            .copied()
                            .unwrap_or(rules);
                        let d = parse::detail(&html, &item.url, detail_rules);
                        if d.body.is_none() {
                            warn(format!("{} 未找到正文", item.url));
                        }
                        notice.author = d.author;
                        notice.origin = d.origin;
                        notice.body = d.body;
                        notice.attachments = d.attachments;
                    }
                    Err(FetchError::Status(code @ 400..=499)) => {
                        warn(format!(
                            "详情 {} 返回 HTTP {code}，仅保存列表信息",
                            item.url
                        ));
                        report.failed += 1;
                    }
                    Err(e) => {
                        warn(format!("抓取详情失败 {}：{e}", item.url));
                        report.failed += 1;
                        continue;
                    }
                }
            }
            match lock(store).upsert_notice(source_id, &notice, &now())? {
                Upsert::Inserted => report.added += 1,
                Upsert::Updated => report.updated += 1,
                Upsert::Unchanged => {}
            }
        }
        if all_known && !opts.full {
            break;
        }
    }
    Ok(())
}
