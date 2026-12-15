//! Source catalog (`sources.toml`): sources, presets and their CSS-selector rules.

use std::collections::BTreeMap;

use nwq_core::{Source, SourceKind};
use scraper::Selector;
use serde::Deserialize;
use url::Url;

use crate::{CrawlError, urls};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesPatch {
    item: Option<String>,
    link: Option<String>,
    date: Option<String>,
    title: Option<String>,
    page: Option<String>,
    body: Option<String>,
    info: Option<String>,
    strip: Option<String>,
    tail: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SourceEntry {
    id: String,
    name: String,
    kind: SourceKind,
    list: String,
    preset: String,
    #[serde(flatten)]
    rules: RulesPatch,
}

#[derive(Debug, Deserialize)]
struct CatalogFile {
    #[serde(default)]
    preset: BTreeMap<String, RulesPatch>,
    #[serde(default)]
    source: Vec<SourceEntry>,
}

/// Selectors and patterns used to parse one source's pages.
#[derive(Debug, Clone)]
pub struct Rules {
    pub(crate) item: Selector,
    pub(crate) link: Selector,
    pub(crate) date: Selector,
    pub(crate) title: Option<Selector>,
    pub(crate) page: String,
    pub(crate) body: Selector,
    pub(crate) info: Selector,
    pub(crate) strip: Option<Selector>,
    /// The list continues, oldest first, up to the last page: crawl it backwards too.
    pub(crate) tail: bool,
}

impl Rules {
    /// Page file name template; `{n}` is the 1-based page offset.
    pub fn page_pattern(&self) -> &str {
        &self.page
    }
}

#[derive(Debug, Clone)]
pub struct SourceSpec {
    pub source: Source,
    list_url: Url,
    rules: Rules,
}

impl SourceSpec {
    pub fn list_url(&self) -> &Url {
        &self.list_url
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }
}

#[derive(Debug)]
pub struct Catalog {
    specs: Vec<SourceSpec>,
}

fn pick(over: &Option<String>, base: &Option<String>) -> Option<String> {
    over.clone().or_else(|| base.clone())
}

fn selector(id: &str, field: &str, s: &str) -> Result<Selector, CrawlError> {
    Selector::parse(s)
        .map_err(|e| CrawlError::Catalog(format!("来源 {id} 的 {field} 选择器无效：{e}")))
}

fn build_rules(id: &str, over: &RulesPatch, base: &RulesPatch) -> Result<Rules, CrawlError> {
    let required = |field: &str, o: &Option<String>, b: &Option<String>| {
        pick(o, b).ok_or_else(|| CrawlError::Catalog(format!("来源 {id} 缺少字段 {field}")))
    };
    let optional = |field: &str, o: &Option<String>, b: &Option<String>| {
        pick(o, b).map(|s| selector(id, field, &s)).transpose()
    };
    let page = required("page", &over.page, &base.page)?;
    if !page.contains("{n}") {
        return Err(CrawlError::Catalog(format!(
            "来源 {id} 的 page 模板缺少 {{n}}"
        )));
    }
    Ok(Rules {
        item: selector(id, "item", &required("item", &over.item, &base.item)?)?,
        link: selector(id, "link", &required("link", &over.link, &base.link)?)?,
        date: selector(id, "date", &required("date", &over.date, &base.date)?)?,
        title: optional("title", &over.title, &base.title)?,
        page,
        body: selector(id, "body", &required("body", &over.body, &base.body)?)?,
        info: selector(id, "info", &required("info", &over.info, &base.info)?)?,
        strip: optional("strip", &over.strip, &base.strip)?,
        tail: over.tail.or(base.tail).unwrap_or(false),
    })
}

impl Catalog {
    pub fn from_toml(text: &str) -> Result<Catalog, CrawlError> {
        let file: CatalogFile =
            toml::from_str(text).map_err(|e| CrawlError::Catalog(e.to_string()))?;
        let mut specs: Vec<SourceSpec> = Vec::new();
        for entry in file.source {
            let id = &entry.id;
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return Err(CrawlError::Catalog(format!(
                    "来源 id {id:?} 只能包含 a-z、0-9 和 -"
                )));
            }
            if specs.iter().any(|s| s.source.id == *id) {
                return Err(CrawlError::Catalog(format!("来源 id {id} 重复")));
            }
            let base = file.preset.get(&entry.preset).ok_or_else(|| {
                CrawlError::Catalog(format!("来源 {id} 引用了未知预设 {}", entry.preset))
            })?;
            let rules = build_rules(id, &entry.rules, base)?;
            let list_url = Url::parse(&entry.list)
                .map_err(|e| CrawlError::Catalog(format!("来源 {id} 的 list 无效：{e}")))?;
            if !matches!(list_url.scheme(), "http" | "https") {
                return Err(CrawlError::Catalog(format!(
                    "来源 {id} 的 list 必须是 http(s) 地址"
                )));
            }
            let list_url = urls::normalize(list_url);
            specs.push(SourceSpec {
                source: Source {
                    id: entry.id.clone(),
                    name: entry.name,
                    kind: entry.kind,
                    list_url: list_url.to_string(),
                },
                list_url,
                rules,
            });
        }
        Ok(Catalog { specs })
    }

    pub fn builtin() -> Result<Catalog, CrawlError> {
        Self::from_toml(include_str!("../sources.toml"))
    }

    pub fn specs(&self) -> &[SourceSpec] {
        &self.specs
    }

    pub fn get(&self, id: &str) -> Option<&SourceSpec> {
        self.specs.iter().find(|s| s.source.id == id)
    }

    /// Empty `ids` selects everything. Result keeps catalog order, without duplicates.
    pub fn select(&self, ids: &[String]) -> Result<Vec<&SourceSpec>, CrawlError> {
        if ids.is_empty() {
            return Ok(self.specs.iter().collect());
        }
        if let Some(bad) = ids.iter().find(|i| self.get(i).is_none()) {
            return Err(CrawlError::UnknownSource {
                id: bad.clone(),
                available: self
                    .specs
                    .iter()
                    .map(|s| s.source.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            });
        }
        Ok(self
            .specs
            .iter()
            .filter(|s| ids.contains(&s.source.id))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn builtin_ids() {
        let c = Catalog::builtin().unwrap();
        let ids: Vec<_> = c.specs().iter().map(|s| s.source.id.as_str()).collect();
        const IDS: [&str; 37] = [
            "school", "jiaowu", "yjshy", "gs", "job", "xuegong", "54youth", "gjc", "zhshw", "nxy",
            "ppc", "yyxy", "dkxy", "cga", "dyxy", "cf", "ylxy", "zhxy", "iswc", "sjxy", "cmee",
            "cie", "air", "food", "wine", "life", "lxy", "hxyyxy", "cem", "ch", "iipe", "fld",
            "is", "mc", "tyb", "cjxy", "zhsz",
        ];
        assert_eq!(ids, IDS);
    }

    const PRESET: &str = r#"
[preset.p]
item = "li"
link = "a[href]"
date = "span"
page = "index{n}.htm"
body = ".article"
info = ".info"
"#;

    #[test]
    fn unknown_preset() {
        let t = format!(
            "{PRESET}\n[[source]]\nid=\"a\"\nname=\"A\"\nkind=\"college\"\nlist=\"https://a.nwafu.edu.cn/i.htm\"\npreset=\"nope\"\n"
        );
        let e = Catalog::from_toml(&t).unwrap_err().to_string();
        assert!(e.contains("nope"), "{e}");
    }

    #[test]
    fn source_overrides_preset() {
        let t = format!(
            "{PRESET}\n[[source]]\nid=\"a\"\nname=\"A\"\nkind=\"college\"\nlist=\"https://a.nwafu.edu.cn/i.htm\"\npreset=\"p\"\ndate=\"em\"\n"
        );
        let c = Catalog::from_toml(&t).unwrap();
        let spec = c.get("a").unwrap();
        let html = r#"<li><em>2026-01-02</em><a href="a.htm">A</a></li>"#;
        let items = parse::list(html, spec.list_url(), spec.rules());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].published.to_string(), "2026-01-02");
    }
}
