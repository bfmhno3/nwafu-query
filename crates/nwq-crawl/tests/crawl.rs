use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

use nwq_crawl::Catalog;
use nwq_crawl::crawl::{CrawlOptions, SourceReport, crawl};
use nwq_crawl::fetch::{Fetch, FetchError};
use nwq_store::Store;
use url::Url;

const HOST: &str = "https://t.nwafu.edu.cn/tzgg/";

struct FakeFetcher {
    pages: RefCell<HashMap<String, Result<String, u16>>>,
    log: RefCell<Vec<String>>,
}

impl FakeFetcher {
    fn new(pages: &[(&str, Result<&str, u16>)]) -> Self {
        let f = FakeFetcher {
            pages: RefCell::default(),
            log: RefCell::default(),
        };
        for (p, r) in pages {
            f.set(p, *r);
        }
        f
    }

    fn set(&self, path: &str, r: Result<&str, u16>) {
        self.pages
            .borrow_mut()
            .insert(format!("{HOST}{path}"), r.map(str::to_owned));
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.borrow_mut())
    }
}

impl Fetch for FakeFetcher {
    async fn get(&self, url: &Url) -> Result<String, FetchError> {
        self.log.borrow_mut().push(url.to_string());
        match self.pages.borrow().get(url.as_str()) {
            Some(Ok(s)) => Ok(s.clone()),
            Some(Err(c)) => Err(FetchError::Status(*c)),
            None => Err(FetchError::Status(404)),
        }
    }
}

const CATALOG: &str = r#"
[preset.p]
[[source]]
id = "t"
name = "T"
kind = "college"
list = "https://t.nwafu.edu.cn/tzgg/index.htm"
preset = "p"
item = "li"
link = "a[href]"
date = "span"
page = "index{n}.htm"
body = ".article"
info = ".info"
"#;

const PAGE0: &str = r#"<ul>
<li><span>2026-12-10</span><a href="a.htm">A</a></li>
<li><span>2026-12-09</span><a href="https://mp.weixin.qq.com/s/x">B</a></li></ul>"#;
const PAGE1: &str = r#"<ul>
<li><span>2026-12-01</span><a href="c.htm">C</a></li>
<li><span>2020-01-01</span><a href="d.htm">D</a></li></ul>"#;
const A: &str = r#"<div class="article"><p>正文A</p><a href="../docs/2026-12/x.pdf">表</a></div>"#;
const C: &str = r#"<div class="article"><p>正文C</p></div>"#;

fn u(p: &str) -> String {
    format!("{HOST}{p}")
}

async fn run(
    f: &FakeFetcher,
    store: &Mutex<Store>,
    full: bool,
    max_pages: Option<u32>,
) -> SourceReport {
    run_with(CATALOG, f, store, full, max_pages).await
}

async fn run_with(
    catalog: &str,
    f: &FakeFetcher,
    store: &Mutex<Store>,
    full: bool,
    max_pages: Option<u32>,
) -> SourceReport {
    let cat = Catalog::from_toml(catalog).unwrap();
    let sel = cat.select(&[]).unwrap();
    let opts = CrawlOptions {
        full,
        since: "2022-01-01"
            .parse::<nwq_core::PartialDate>()
            .unwrap()
            .first_day(),
        max_pages,
    };
    let mut r = crawl(f, store, &cat, &sel, &opts, &|_| {}).await.unwrap();
    r.remove(0)
}

fn fixture() -> FakeFetcher {
    FakeFetcher::new(&[
        ("index.htm", Ok(PAGE0)),
        ("index1.htm", Ok(PAGE1)),
        ("a.htm", Ok(A)),
        ("c.htm", Err(500)),
    ])
}

#[tokio::test]
async fn incremental_runs() {
    let f = fixture();
    let store = Mutex::new(Store::open_in_memory().unwrap());

    let r = run(&f, &store, false, None).await;
    assert_eq!((r.added, r.updated, r.failed), (2, 0, 1));
    assert_eq!(r.error, None);
    assert_eq!(
        f.take_log(),
        [
            u("index.htm"),
            u("a.htm"),
            u("index1.htm"),
            u("c.htm"),
            u("index2.htm")
        ]
    );
    {
        let s = store.lock().unwrap();
        let a = s.get_notice(&u("a.htm")).unwrap().unwrap();
        assert!(a.body.unwrap().starts_with("正文A"));
        assert_eq!(a.attachments.len(), 1);
        assert_eq!(a.attachments[0].ext.as_deref(), Some("pdf"));
        let b = s
            .get_notice("https://mp.weixin.qq.com/s/x")
            .unwrap()
            .unwrap();
        assert_eq!(b.body, None);
        assert!(s.get_notice(&u("c.htm")).unwrap().is_none());
        assert!(s.get_notice(&u("d.htm")).unwrap().is_none());
    }

    f.set("c.htm", Ok(C));
    let r = run(&f, &store, false, None).await;
    assert_eq!((r.added, r.updated, r.failed), (0, 0, 0));
    assert_eq!(f.take_log(), [u("index.htm")]);

    let r = run(&f, &store, true, None).await;
    assert_eq!((r.added, r.updated, r.failed), (1, 0, 0));
    assert!(f.take_log().contains(&u("a.htm")));
    assert_eq!(store.lock().unwrap().status().unwrap().notices, 3);
}

#[tokio::test]
async fn file_entries_are_attachments() {
    let page =
        r#"<ul><li><span>2026-12-10</span><a href="../docs/2026-12/x.pdf">值班表</a></li></ul>"#;
    let f = FakeFetcher::new(&[("index.htm", Ok(page))]);
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let r = run(&f, &store, false, None).await;
    assert_eq!(r.added, 1);
    assert!(f.take_log().iter().all(|l| !l.ends_with(".pdf")));
    let n = store
        .lock()
        .unwrap()
        .get_notice("https://t.nwafu.edu.cn/docs/2026-12/x.pdf")
        .unwrap()
        .unwrap();
    assert_eq!(n.body, None);
    assert_eq!(n.attachments.len(), 1);
    assert_eq!(n.attachments[0].name, "值班表");
    assert_eq!(n.attachments[0].ext.as_deref(), Some("pdf"));
}

#[tokio::test]
async fn detail_uses_rules_of_its_host() {
    let catalog = format!(
        "{CATALOG}\n[[source]]\nid = \"u\"\nname = \"U\"\nkind = \"college\"\nlist = \"https://u.nwafu.edu.cn/tzgg/index.htm\"\npreset = \"p\"\nitem = \"li\"\nlink = \"a[href]\"\ndate = \"span\"\npage = \"index{{n}}.htm\"\nbody = \".cont\"\ninfo = \".info\"\n"
    );
    let page = r#"<ul><li><span>2026-12-10</span><a href="https://u.nwafu.edu.cn/tzgg/x.htm">X</a></li></ul>"#;
    let f = FakeFetcher::new(&[("index.htm", Ok(page))]);
    f.pages.borrow_mut().insert(
        "https://u.nwafu.edu.cn/tzgg/x.htm".to_owned(),
        Ok(r#"<div class="cont"><p>正文U</p></div>"#.to_owned()),
    );
    let store = Mutex::new(Store::open_in_memory().unwrap());
    run_with(&catalog, &f, &store, false, None).await;
    let n = store
        .lock()
        .unwrap()
        .get_notice("https://u.nwafu.edu.cn/tzgg/x.htm")
        .unwrap()
        .unwrap();
    assert_eq!(n.body.as_deref(), Some("正文U"));
}

#[tokio::test]
async fn empty_first_page_is_error() {
    let f = FakeFetcher::new(&[("index.htm", Ok("<html></html>"))]);
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let r = run(&f, &store, false, None).await;
    assert!(r.error.unwrap().contains("0 条"));
}

#[tokio::test]
async fn max_pages_limits_list_pages() {
    let f = fixture();
    let store = Mutex::new(Store::open_in_memory().unwrap());
    run(&f, &store, false, Some(1)).await;
    let lists: Vec<_> = f
        .take_log()
        .into_iter()
        .filter(|l| l.contains("/index"))
        .collect();
    assert_eq!(lists, [u("index.htm")]);
}

#[tokio::test]
async fn tail_pages_walk_backwards_until_out_of_window() {
    let catalog = format!("{CATALOG}tail = true\n");
    let head = r#"<p><a href="index3.htm">末页</a></p><ul>
<li><span>2026-12-10</span><a href="a.htm">A</a></li></ul>"#;
    let old = r#"<ul><li><span>2010-01-01</span><a href="o.htm">O</a></li></ul>"#;
    let tail3 = r#"<ul><li><span>2025-06-01</span><a href="x.htm">X</a></li>
<li><span>2025-12-01</span><a href="y.htm">Y</a></li></ul>"#;
    let f = FakeFetcher::new(&[
        ("index.htm", Ok(head)),
        ("index1.htm", Ok(old)),
        ("index2.htm", Ok(old)),
        ("index3.htm", Ok(tail3)),
        ("a.htm", Ok(A)),
        ("x.htm", Ok(C)),
        ("y.htm", Ok(C)),
    ]);
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let r = run_with(&catalog, &f, &store, false, None).await;
    assert_eq!((r.added, r.failed, r.error), (3, 0, None));
    let lists: Vec<_> = f
        .take_log()
        .into_iter()
        .filter(|l| l.contains("/index"))
        .collect();
    // head stops at the first fully old page; the tail starts at the last page.
    assert_eq!(
        lists,
        [
            u("index.htm"),
            u("index1.htm"),
            u("index3.htm"),
            u("index2.htm")
        ]
    );
}
