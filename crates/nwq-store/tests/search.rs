use chrono::NaiveDate;
use nwq_core::{Attachment, Notice, Query, Source, SourceKind, Term, TextField};
use nwq_store::{SearchOptions, Sort, Store, StoreError};

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn att(name: &str) -> Attachment {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_owned());
    Attachment {
        name: name.to_owned(),
        url: format!("https://x.test/{name}"),
        ext,
    }
}

fn notice(
    key: &str,
    title: &str,
    published: NaiveDate,
    body: Option<&str>,
    atts: &[&str],
) -> Notice {
    Notice {
        url: format!("https://x.test/{key}"),
        title: title.to_owned(),
        published,
        author: None,
        origin: None,
        body: body.map(str::to_owned),
        attachments: atts.iter().map(|a| att(a)).collect(),
    }
}

fn src(id: &str, name: &str, kind: SourceKind) -> Source {
    Source {
        id: id.into(),
        name: name.into(),
        kind,
        list_url: format!("https://{id}.test/"),
    }
}

fn fixture() -> Store {
    let mut s = Store::open_in_memory().unwrap();
    s.sync_sources(&[
        src("school", "学校通知公告", SourceKind::School),
        src("jiaowu", "教务处", SourceKind::Department),
        src("cie", "信息工程学院", SourceKind::College),
    ])
    .unwrap();
    let rows = [
        (
            "jiaowu",
            notice(
                "A",
                "关于国家奖学金评审的通知",
                date(2026, 9, 15),
                Some("研究生 线上提交"),
                &["申请表.xlsx"],
            ),
        ),
        (
            "cie",
            notice(
                "B",
                "推免工作安排",
                date(2025, 10, 1),
                Some("本科生推免"),
                &[],
            ),
        ),
        (
            "school",
            notice("C", "5%名额", date(2024, 3, 1), None, &["名单.pdf"]),
        ),
        (
            "cie",
            notice(
                "D",
                "ABC Lab 招新",
                date(2026, 1, 10),
                Some("本学期奖学金申请即将开始，请关注后续安排"),
                &[],
            ),
        ),
        (
            "jiaowu",
            notice("E", "500人名单", date(2023, 5, 1), None, &[]),
        ),
    ];
    for (sid, n) in &rows {
        s.upsert_notice(sid, n, "2026-01-01T00:00:00Z").unwrap();
    }
    let c = s.notice_id("https://x.test/C").unwrap().unwrap();
    s.link_source(c, "cie").unwrap();
    s
}

fn id(s: &Store, k: &str) -> i64 {
    s.notice_id(&format!("https://x.test/{k}"))
        .unwrap()
        .unwrap()
}

fn ids(s: &Store, q: &str) -> Vec<i64> {
    let q = q.parse::<Query>().unwrap();
    s.search(
        &q,
        &SearchOptions {
            sort: Sort::Date,
            limit: None,
        },
    )
    .unwrap()
    .hits
    .iter()
    .map(|h| h.id)
    .collect()
}

#[test]
fn query_matrix() {
    let s = fixture();
    let (a, b, c, d, e) = (
        id(&s, "A"),
        id(&s, "B"),
        id(&s, "C"),
        id(&s, "D"),
        id(&s, "E"),
    );
    let cases: Vec<(&str, Vec<i64>)> = vec![
        ("奖学金", vec![a, d]),
        ("t:奖学金", vec![a]),
        ("推免", vec![b]),
        ("file:申请表", vec![a]),
        ("ext:xlsx", vec![a]),
        ("src:cie", vec![d, b, c]),
        ("src:教务", vec![a, e]),
        ("kind:school", vec![c]),
        ("after:2026", vec![a, d]),
        ("before:2024-03", vec![c, e]),
        ("has:attachment", vec![a, c]),
        ("-研究生", vec![d, b, c, e]),
        ("-本科", vec![a, d, c, e]),
        ("t:推免 OR t:abc", vec![d, b]),
        ("/abc/", vec![d]),
        ("t:/^推免/", vec![b]),
        ("5%", vec![c]),
        ("", vec![a, d, b, c, e]),
    ];
    for (q, want) in cases {
        assert_eq!(ids(&s, q), want, "query {q:?}");
    }
}

#[test]
fn bad_regex_is_store_error() {
    let s = fixture();
    let q = Query::Term(Term::Regex {
        field: TextField::Any,
        pattern: "(".into(),
    });
    let r = s.search(
        &q,
        &SearchOptions {
            sort: Sort::Date,
            limit: None,
        },
    );
    assert!(matches!(r, Err(StoreError::Regex(_))));
}

#[test]
fn quotes_do_not_break_fts() {
    let s = fixture();
    let q = Query::Term(Term::Text {
        field: TextField::Any,
        text: "a\"bc".into(),
    });
    assert!(
        s.search(
            &q,
            &SearchOptions {
                sort: Sort::Date,
                limit: None
            }
        )
        .is_ok()
    );
}

#[test]
fn relevance_ranking() {
    let s = fixture();
    let (a, b, d) = (id(&s, "A"), id(&s, "B"), id(&s, "D"));
    let q = "奖学金 OR 推免".parse::<Query>().unwrap();
    let r = s
        .search(
            &q,
            &SearchOptions {
                sort: Sort::Relevance,
                limit: None,
            },
        )
        .unwrap();
    assert!(r.ranked);
    let got: Vec<i64> = r.hits.iter().map(|h| h.id).collect();
    assert_eq!(got.len(), 3);
    assert!(got[..2].contains(&a) && got[..2].contains(&d));
    assert_eq!(got[2], b);

    let q = "推免".parse::<Query>().unwrap();
    let r = s
        .search(
            &q,
            &SearchOptions {
                sort: Sort::Relevance,
                limit: None,
            },
        )
        .unwrap();
    assert!(!r.ranked);
}

#[test]
fn limit_and_truncation() {
    let s = fixture();
    let q = Query::And(vec![]);
    let r = s
        .search(
            &q,
            &SearchOptions {
                sort: Sort::Date,
                limit: Some(1),
            },
        )
        .unwrap();
    assert_eq!(r.hits.len(), 1);
    assert!(r.truncated);
    let r = s
        .search(
            &q,
            &SearchOptions {
                sort: Sort::Date,
                limit: Some(10),
            },
        )
        .unwrap();
    assert!(!r.truncated);
}

#[test]
fn record_and_stats() {
    let s = fixture();
    let rec = s.record(id(&s, "C")).unwrap().unwrap();
    let ids: Vec<&str> = rec.sources.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids, ["cie", "school"]);
    assert_eq!(rec.notice.body, None);
    assert!(s.record(9999).unwrap().is_none());

    let st = s.source_stats().unwrap();
    let got: Vec<_> = st
        .iter()
        .map(|x| (x.source.id.as_str(), x.notices, x.latest))
        .collect();
    assert_eq!(
        got,
        [
            ("school", 1, Some(date(2024, 3, 1))),
            ("jiaowu", 2, Some(date(2026, 9, 15))),
            ("cie", 3, Some(date(2026, 1, 10))),
        ]
    );
}
