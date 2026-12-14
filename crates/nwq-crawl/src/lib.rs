//! Source catalog, HTTP fetching, list/detail page parsing, incremental crawling.

pub mod catalog;
pub mod crawl;
pub mod fetch;
pub mod parse;
pub mod urls;

pub use catalog::{Catalog, Rules, SourceSpec};

#[derive(Debug, thiserror::Error)]
pub enum CrawlError {
    #[error("来源目录无效：{0}")]
    Catalog(String),
    #[error("未知来源 {id}，可用：{available}")]
    UnknownSource { id: String, available: String },
    #[error("初始化 HTTP 客户端失败：{0}")]
    Client(#[source] reqwest::Error),
    #[error("请求 {url} 失败：{source}")]
    Fetch {
        url: String,
        #[source]
        source: fetch::FetchError,
    },
    #[error("{url} 首页解析出 0 条，模板可能已失效")]
    EmptyFirstPage { url: String },
    #[error(transparent)]
    Store(#[from] nwq_store::StoreError),
}
