use nwq_core::Attachment;
use nwq_crawl::Catalog;
use nwq_crawl::parse::{self, ListItem};
use url::Url;

fn spec_parts(id: &str) -> (Url, nwq_crawl::Rules) {
    let c = Catalog::builtin().unwrap();
    let s = c.get(id).unwrap();
    (s.list_url().clone(), s.rules().clone())
}

fn list(id: &str, html: &str) -> Vec<ListItem> {
    let (u, r) = spec_parts(id);
    parse::list(html, &u, &r)
}

fn detail(id: &str, page: &str, html: &str) -> parse::Detail {
    let (_, r) = spec_parts(id);
    parse::detail(html, &Url::parse(page).unwrap(), &r)
}

fn att(name: &str, url: &str, ext: &str) -> Attachment {
    Attachment {
        name: name.into(),
        url: url.into(),
        ext: Some(ext.into()),
    }
}

#[test]
fn school_list() {
    let items = list("school", include_str!("fixtures/school/list.htm"));
    assert_eq!(items.len(), 20);
    assert!(
        items
            .iter()
            .all(|i| i.url.scheme() == "https" && !i.url.host_str().unwrap().contains("nwsuaf"))
    );
    assert_eq!(
        items[0],
        ListItem {
            url: Url::parse(
                "https://www.nwafu.edu.cn/whwm/tzgg/3aa158020b5144bfa1b3fafe01e7c072.htm"
            )
            .unwrap(),
            title: "关于招募西北农林科技大学校史馆志愿者的通知".into(),
            published: "2026-09-29".parse().unwrap(),
        }
    );
    assert!(
        items
            .iter()
            .any(|i| i.url.host_str() == Some("gs.nwafu.edu.cn"))
    );
    assert!(
        items
            .iter()
            .any(|i| i.url.host_str() == Some("mp.weixin.qq.com"))
    );
}

#[test]
fn jiaowu_list() {
    let items = list("jiaowu", include_str!("fixtures/jiaowu/list.htm"));
    assert_eq!(items.len(), 20);
    assert_eq!(
        items[0].url.as_str(),
        "https://jiaowu.nwafu.edu.cn/tzggB/ddb160b871e44429ba8d9f9d6357b5db.htm"
    );
    assert_eq!(
        items[0].title,
        "关于举办教师教学创新成果系列分享（第九期）的通知"
    );
    assert_eq!(items[0].published.to_string(), "2026-12-14");
}

#[test]
fn cie_list() {
    let html = include_str!("fixtures/cie/list.htm");
    let expected = html.matches("<li><span>[").count();
    let items = list("cie", html);
    assert_eq!(items.len(), expected);
    assert!(items.iter().all(|i| !i.title.contains('\n')));
    assert!(items.iter().any(|i| i.title.contains("野生大熊猫个体")));
}

#[test]
fn school_detail() {
    let d = detail(
        "school",
        "https://www.nwafu.edu.cn/whwm/tzgg/7ab00a8349e847d49f79aa2901edf841.htm",
        include_str!("fixtures/school/detail.htm"),
    );
    assert_eq!((d.author, d.origin), (None, None));
    assert!(d.attachments.is_empty());
    let body = d.body.unwrap();
    assert!(body.starts_with("全体师生："), "{body}");
    assert!(body.contains("2026年11月13日"));
    assert!(!body.contains("gpCmsArticle00") && !body.contains("发布日期"));
}

#[test]
fn school_detail_gs() {
    let d = detail(
        "school",
        "https://gs.nwafu.edu.cn/tzggB/b33576dc59174de99cb4bfebd5a2ec03.htm",
        include_str!("fixtures/school/detail-gs.htm"),
    );
    assert_eq!((d.author, d.origin), (None, None));
    assert!(d.attachments.is_empty());
    let body = d.body.unwrap();
    assert!(body.starts_with("南校供暖用户："), "{body}");
    assert!(!body.contains("gpCmsArticle00"));
}

#[test]
fn jiaowu_detail() {
    let d = detail(
        "jiaowu",
        "https://jiaowu.nwafu.edu.cn/tzggB/c01bebaae59f458db12d4df2e4825a66.htm",
        include_str!("fixtures/jiaowu/detail.htm"),
    );
    assert_eq!(d.author.as_deref(), Some("教学发展中心"));
    assert_eq!(d.origin.as_deref(), Some("培训办公室"));
    let body = d.body.unwrap();
    assert!(body.contains("各学院（部）："));
    assert!(body.contains("联系电话：87080241"));
    for bad in [
        "相关附件",
        "发布日期",
        "关于公布2027年教师单科进修人员名单及报送",
    ] {
        assert!(!body.contains(bad), "{bad}");
    }
    assert_eq!(
        d.attachments,
        vec![
            att(
                "附件1：西北农林科技大学2027年教师单科进修计划汇总表.xlsx",
                "https://jiaowu.nwafu.edu.cn/docs//2026-11/6c615e2207dc49a8bb8c7935e180cea0.xlsx",
                "xlsx"
            ),
            att(
                "附件2：西北农林科技大学教师进修申请表.doc",
                "https://jiaowu.nwafu.edu.cn/docs//2026-11/dd86fddf5b774887820cf8b640d42b6a.doc",
                "doc"
            ),
            att(
                "附件3：单科进修总结大纲.docx",
                "https://jiaowu.nwafu.edu.cn/docs//2026-11/30a909a57b1e4a95ba2e10de41ca0742.docx",
                "docx"
            ),
        ]
    );
}

#[test]
fn cie_detail() {
    let d = detail(
        "cie",
        "https://cie.nwafu.edu.cn/dtytz/tzgg/b335d5b8e9d5471aa21b8b0108d3e9a3.htm",
        include_str!("fixtures/cie/detail.htm"),
    );
    assert_eq!((d.author, d.origin), (None, None));
    let body = d.body.unwrap();
    assert!(body.contains("筑梦奖学金奖励标准为每人每年4000元"));
    assert!(!body.contains("gpCmsArticle00") && !body.contains("浏览次数"));
    assert_eq!(
        d.attachments,
        vec![
            att(
                "附件1：筑梦奖学金申请表.doc",
                "https://cie.nwafu.edu.cn/docs/2026-12/b1ccb2c2e9d74c85b48c3b2a1958d4b9.doc",
                "doc"
            ),
            att(
                "附件2：筑梦奖学金名单汇总表.xls",
                "https://cie.nwafu.edu.cn/docs/2026-12/5413430488474b7695497b1b47d3b65a.xls",
                "xls"
            ),
        ]
    );
}

#[test]
fn school_last_page() {
    let (_, r) = spec_parts("school");
    let html = include_str!("fixtures/school/list.htm");
    assert_eq!(parse::last_page(html, &r), Some(148));
}
