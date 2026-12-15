//! List and detail page parsing. Synchronous: `scraper::Html` never crosses an `.await`.

use std::collections::HashSet;
use std::sync::LazyLock;

use chrono::NaiveDate;
use nwq_core::Attachment;
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use url::Url;

use crate::catalog::Rules;
use crate::urls;

// Literal patterns: `Regex::new` cannot fail on them.
static DATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d{4})\D+(\d{1,2})\D+(\d{1,2})").expect("valid regex"));
// Day-first cards: `11 2026-12`; anchored so titles cannot match.
static DMY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\D*(\d{1,2})\D+(\d{4})\D+(\d{1,2})\D*$").expect("valid regex"));
static LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(作者|来源|发布日期|发布时间|时间|浏览次数|点击次数|字号)\s*[：:]")
        .expect("valid regex")
});

const BLOCKS: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "tr",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "table",
    "ul",
    "ol",
    "section",
    "article",
    "blockquote",
    "pre",
    "dd",
    "dt",
];
const FILE_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "zip", "rar", "7z", "wps",
];

/// Collapses every whitespace run (incl. U+3000, U+00A0) to one space.
fn clean(s: &str) -> String {
    s.split(char::is_whitespace)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn text_of(el: ElementRef<'_>) -> String {
    clean(&el.text().collect::<String>())
}

pub fn list_date(text: &str) -> Option<NaiveDate> {
    if let Some(c) = DATE_RE.captures(text) {
        return NaiveDate::from_ymd_opt(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?);
    }
    let c = DMY_RE.captures(text)?;
    NaiveDate::from_ymd_opt(c[2].parse().ok()?, c[3].parse().ok()?, c[1].parse().ok()?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub url: Url,
    pub title: String,
    pub published: NaiveDate,
}

/// Link text with a leading/trailing list date removed; `None` if nothing is left.
fn strip_date(title: String, date: &str) -> Option<String> {
    let t = title
        .strip_prefix(date)
        .or_else(|| title.strip_suffix(date))
        .unwrap_or(&title)
        .trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn parse_item(item: ElementRef<'_>, page_url: &Url, rules: &Rules) -> Option<ListItem> {
    let link = if rules.link.matches(&item) {
        item
    } else {
        item.select(&rules.link).next()?
    };
    let url = page_url.join(link.value().attr("href")?).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let url = urls::normalize(url);
    let date_text = text_of(item.select(&rules.date).next()?);
    let published = list_date(&date_text)?;
    let from_sel = rules
        .title
        .as_ref()
        .and_then(|sel| item.select(sel).next())
        .map(text_of)
        .filter(|t| !t.is_empty());
    let title = from_sel
        .or_else(|| {
            link.value()
                .attr("title")
                .map(clean)
                .filter(|t| !t.is_empty())
        })
        .or_else(|| strip_date(text_of(link), &date_text))?;
    Some(ListItem {
        url,
        title,
        published,
    })
}

pub fn list(html: &str, page_url: &Url, rules: &Rules) -> Vec<ListItem> {
    let doc = Html::parse_document(html);
    let mut seen = HashSet::new();
    doc.select(&rules.item)
        .filter_map(|el| parse_item(el, page_url, rules))
        .filter(|i| seen.insert(i.url.clone()))
        .collect()
}

/// Highest page offset linked from a list page (e.g. `index148.htm` → 148).
pub fn last_page(html: &str, rules: &Rules) -> Option<u32> {
    let pattern = regex::escape(rules.page_pattern()).replace(r"\{n\}", r"(\d+)");
    let re = Regex::new(&pattern).ok()?;
    re.captures_iter(html)
        .filter_map(|c| c[1].parse().ok())
        .max()
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Detail {
    pub author: Option<String>,
    pub origin: Option<String>,
    pub body: Option<String>,
    pub attachments: Vec<Attachment>,
}

fn label_value(info: &str, label: &str) -> Option<String> {
    let labels: Vec<_> = LABEL_RE.captures_iter(info).collect();
    for (i, c) in labels.iter().enumerate() {
        if &c[1] != label {
            continue;
        }
        let start = c.get(0)?.end();
        let end = labels
            .get(i + 1)
            .and_then(|n| n.get(0))
            .map_or(info.len(), |m| m.start());
        let v = info[start..end].trim();
        return (!v.is_empty()).then(|| v.to_owned());
    }
    None
}

fn walk(el: ElementRef<'_>, strip: Option<&Selector>, out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) => {
                let Some(c) = ElementRef::wrap(child) else {
                    continue;
                };
                let name = e.name();
                if matches!(name, "script" | "style") || strip.is_some_and(|s| s.matches(&c)) {
                    continue;
                }
                let block = BLOCKS.contains(&name);
                if block {
                    out.push('\n');
                }
                walk(c, strip, out);
                if block {
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
}

fn ext_of(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    (!ext.is_empty() && ext.len() <= 8 && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| ext.to_ascii_lowercase())
}

/// `(last path segment, extension)` when `url` points at a downloadable file.
fn file_link(url: &Url) -> Option<(String, Option<String>)> {
    let segment = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("")
        .to_owned();
    let ext = ext_of(&segment);
    let is_file =
        url.path().contains("/docs/") || ext.as_deref().is_some_and(|e| FILE_EXTS.contains(&e));
    is_file.then_some((segment, ext))
}

/// An attachment for a list entry that links straight to a file.
pub fn file_attachment(url: &Url, title: &str) -> Option<Attachment> {
    let (_, ext) = file_link(url)?;
    Some(Attachment {
        name: title.to_owned(),
        url: url.to_string(),
        ext,
    })
}

fn attachments(doc: &Html, page_url: &Url) -> Vec<Attachment> {
    // Literal selector: cannot fail to parse.
    let Ok(sel) = Selector::parse("a[href], iframe") else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&sel) {
        let attr = if a.value().name() == "iframe" {
            a.value().attr("data-src").or_else(|| a.value().attr("src"))
        } else {
            a.value().attr("href")
        };
        let Some(url) = attr
            .and_then(|h| page_url.join(h).ok())
            .filter(|u| matches!(u.scheme(), "http" | "https"))
        else {
            continue;
        };
        let Some((segment, seg_ext)) = file_link(&url) else {
            continue;
        };
        let url = urls::normalize(url);
        if !seen.insert(url.clone()) {
            continue;
        }
        let name = Some(a.value().attr("download").map(clean).unwrap_or_default())
            .filter(|n| !n.is_empty())
            .or_else(|| Some(text_of(a)).filter(|n| !n.is_empty()))
            .unwrap_or(segment);
        let ext = seg_ext.or_else(|| ext_of(&name));
        out.push(Attachment {
            name,
            url: url.to_string(),
            ext,
        });
    }
    out
}

pub fn detail(html: &str, page_url: &Url, rules: &Rules) -> Detail {
    let doc = Html::parse_document(html);
    let info = doc.select(&rules.info).next().map(text_of);
    let author = info.as_deref().and_then(|i| label_value(i, "作者"));
    let origin = info.as_deref().and_then(|i| label_value(i, "来源"));
    let body = doc.select(&rules.body).next().and_then(|el| {
        let mut raw = String::new();
        walk(el, rules.strip.as_ref(), &mut raw);
        let text = raw
            .lines()
            .map(clean)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        (!text.is_empty()).then_some(text)
    });
    Detail {
        author,
        origin,
        body,
        attachments: attachments(&doc, page_url),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Catalog;

    fn rules(id: &str) -> (Url, Rules) {
        let c = Catalog::builtin().unwrap();
        let s = c.get(id).unwrap();
        (s.list_url().clone(), s.rules().clone())
    }

    #[test]
    fn empty_title_attr_falls_back_to_text() {
        let (u, r) = rules("jiaowu");
        let html = r#"<li><span>[2026-01-02]</span><a href="a.htm" title="">  标题  一 </a></li>"#;
        let items = list(html, &u, &r);
        assert_eq!(items[0].title, "标题 一");
    }

    #[test]
    fn li_without_date_skipped() {
        let (u, r) = rules("jiaowu");
        let html = r#"<li><a href="a.htm">共 3 条</a></li><li><span>2026-1-2</span><a href="b.htm">B</a></li>"#;
        let items = list(html, &u, &r);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].url.as_str(),
            "https://jiaowu.nwafu.edu.cn/tzggB/b.htm"
        );
    }

    #[test]
    fn newline_in_title_collapsed() {
        let (u, r) = rules("cie");
        let html = "<li><span>[2026-01-02]</span><a href=\"a.htm\" title=\"甲\n乙\">x</a></li>";
        assert_eq!(list(html, &u, &r)[0].title, "甲 乙");
    }

    #[test]
    fn empty_info_labels_are_none() {
        let (u, r) = rules("cie");
        let html = "<div class=\"article\"><div class=\"info\">作者：　　来源：　　发布日期：2026-12-11</div><p>正文</p></div>";
        let d = detail(html, &u, &r);
        assert_eq!((d.author, d.origin), (None, None));
        assert_eq!(d.body.as_deref(), Some("正文"));
    }

    #[test]
    fn info_labels_filled() {
        let (u, r) = rules("cie");
        let html = "<div class=\"article\"><div class=\"info\">作者：甲　　来源：乙乙　　发布日期：2026-12-11</div><p>正文</p></div>";
        let d = detail(html, &u, &r);
        assert_eq!(d.author.as_deref(), Some("甲"));
        assert_eq!(d.origin.as_deref(), Some("乙乙"));
    }

    #[test]
    fn style_excluded_from_body() {
        let (u, r) = rules("cie");
        let html = "<div class=\"article\"><style>.x{color:red}</style><p>甲</p><p>乙</p></div>";
        assert_eq!(detail(html, &u, &r).body.as_deref(), Some("甲\n乙"));
    }

    #[test]
    fn day_first_dates() {
        let d = |s| list_date(s).map(|d| d.to_string());
        assert_eq!(d("11 2026-12").as_deref(), Some("2026-12-11"));
        assert_eq!(d("09 2026-09").as_deref(), Some("2026-09-09"));
        assert_eq!(d("2026 09-29").as_deref(), Some("2026-09-29"));
        assert_eq!(d("12-11"), None);
        assert_eq!(d("2026-12"), None);
    }

    #[test]
    fn item_may_be_the_link() {
        let t = "[preset.p]\nitem=\"#l > a\"\npage=\"i{n}.htm\"\nlink=\"a[href]\"\ndate=\".d\"\ntitle=\"h3\"\nbody=\"b\"\ninfo=\"i\"\n[[source]]\nid=\"a\"\nname=\"A\"\nkind=\"college\"\nlist=\"https://a.nwafu.edu.cn/i.htm\"\npreset=\"p\"\n";
        let c = Catalog::from_toml(t).unwrap();
        let s = c.get("a").unwrap();
        let html =
            r#"<div id="l"><a href="a.htm"><div class="d">09 2026-09</div><h3>标题</h3></a></div>"#;
        let items = list(html, s.list_url(), s.rules());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "标题");
        assert_eq!(items[0].published.to_string(), "2026-09-09");
    }

    #[test]
    fn date_stripped_from_link_text_title() {
        let (u, r) = rules("jiaowu");
        let html = r#"<li><a href="a.htm"><span>2026-12-11</span>标题</a></li>"#;
        assert_eq!(list(html, &u, &r)[0].title, "标题");
    }

    #[test]
    fn time_label_recognized() {
        let (u, r) = rules("cie");
        let html = "<div class=\"article\"><div class=\"info\">来源： 作者： 时间：2026-12-09</div><p>正文</p></div>";
        let d = detail(html, &u, &r);
        assert_eq!((d.author, d.origin), (None, None));
    }

    #[test]
    fn iframe_file_is_attachment() {
        let (u, r) = rules("cie");
        let html = r#"<div class="article"><iframe src="../pdf_view/viewer.html" data-src="../docs/2026-12/x.pdf"></iframe></div>"#;
        let d = detail(html, &u, &r);
        assert_eq!(d.attachments.len(), 1);
        assert_eq!(d.attachments[0].name, "x.pdf");
        assert_eq!(d.attachments[0].ext.as_deref(), Some("pdf"));
    }
}
