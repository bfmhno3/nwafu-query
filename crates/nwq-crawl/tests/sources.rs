use std::collections::BTreeSet;

use nwq_crawl::{Catalog, parse};
use url::Url;

struct Case {
    id: &'static str,
    items: usize,
    first_title: &'static str,
    first_date: &'static str,
    detail_url: &'static str,
    /// Snippet the body must contain; `None` when the notice has no text body
    /// (PDF iframe, image or attachment only).
    body: Option<&'static str>,
    attachments: usize,
}

const CASES: &[Case] = &[
    Case {
        id: "school",
        items: 20,
        first_title: r#"关于招募西北农林科技大学校史馆志愿者的通知"#,
        first_date: "2026-09-29",
        detail_url: "https://www.nwafu.edu.cn/whwm/tzgg/7ab00a8349e847d49f79aa2901edf841.htm",
        body: Some(r#"全体师生："#),
        attachments: 0,
    },
    Case {
        id: "jiaowu",
        items: 20,
        first_title: r#"关于举办教师教学创新成果系列分享（第九期）的通知"#,
        first_date: "2026-12-14",
        detail_url: "https://jiaowu.nwafu.edu.cn/tzggB/c01bebaae59f458db12d4df2e4825a66.htm",
        body: Some(r#"各学院（部）："#),
        attachments: 3,
    },
    Case {
        id: "yjshy",
        items: 20,
        first_title: r#"【培养】关于举办西北农林科技大学“智汇前研”研究生学术论坛第三期分论坛的通知"#,
        first_date: "2026-12-11",
        detail_url: "https://yjshy.nwafu.edu.cn/tzgg/py/1bee0b3e3c274db88760942652236be7.htm",
        body: Some(r#"各相关学院及研究生："#),
        attachments: 2,
    },
    Case {
        id: "gs",
        items: 10,
        first_title: r#"北校部分区域停水公告"#,
        first_date: "2026-12-11",
        detail_url: "https://gs.nwafu.edu.cn/tzggB/ef2ca480c36a4e0bb3bd3e0241af76b0.htm",
        body: Some(r#"北校区各用水户："#),
        attachments: 0,
    },
    Case {
        id: "job",
        items: 20,
        first_title: r#"高校毕业生等青年就业创业政策汇编（2024版）"#,
        first_date: "2024-06-20",
        detail_url: "https://job.nwafu.edu.cn/xwgg/tzgg/ce9b387ebb4c4de4952d20e5a729aa57.htm",
        body: Some(r#"各省、自治区、直辖市"#),
        attachments: 1,
    },
    Case {
        id: "xuegong",
        items: 10,
        first_title: r#"党委学工部（学生处/人民武装部）2026年秋季学期节假日和周末值班安排表"#,
        first_date: "2026-09-09",
        detail_url: "https://xuegong.nwafu.edu.cn/tzgg/e407813d76334a2fb46cbbe9b5779903.htm",
        body: None,
        attachments: 0,
    },
    Case {
        id: "54youth",
        items: 20,
        first_title: r#"关于召开学校第十次学生代表大会暨第十次研究生代表大会的通知"#,
        first_date: "2026-12-11",
        detail_url: "https://54youth.nwafu.edu.cn/twsy/tzgg/0d7d12732e4a420ea90ffa5a7b9d5f90.htm",
        body: Some(r#"各学院团委（团总支）"#),
        attachments: 1,
    },
    Case {
        id: "gjc",
        items: 20,
        first_title: r#"2026年国际处国庆节值班安排表"#,
        first_date: "2026-09-21",
        detail_url: "https://gjc.nwafu.edu.cn/tzgg/bbdfe9c63ae845039df43d317f3ac435.htm",
        body: Some(r#"2026年国际处国庆"#),
        attachments: 0,
    },
    Case {
        id: "zhshw",
        items: 20,
        first_title: r#"西北农林科技大学本科招生咨询电话变更的公告"#,
        first_date: "2026-12-02",
        detail_url: "https://zhshw.nwafu.edu.cn/zszn/zsdt/048ffed3536f4b66a8fe6b3825ebe6d1.htm",
        body: Some(r#"各位考生、家长及广大"#),
        attachments: 0,
    },
    Case {
        id: "nxy",
        items: 20,
        first_title: r#"农学院关于开展2026年度国有资产年终清查盘点工作的通知"#,
        first_date: "2026-11-02",
        detail_url: "https://nxy.nwafu.edu.cn/xytz/tzgg_xwzx/ea484061d1fb43449d9ad4ba4682e6ba.htm",
        body: None,
        attachments: 6,
    },
    Case {
        id: "ppc",
        items: 20,
        first_title: r#"关于2026年度筑梦奖学金、新长城大学生资助项目拟推荐学生名单的公示"#,
        first_date: "2026-12-15",
        detail_url: "https://ppc.nwafu.edu.cn/tzgg/c1c534a555434d23a820bc47bc087572.htm",
        body: Some(r#"各学生班："#),
        attachments: 1,
    },
    Case {
        id: "yyxy",
        items: 20,
        first_title: r#"园艺学院关于2026年研究生中期考核工作安排的通知"#,
        first_date: "2026-10-26",
        detail_url: "https://yyxy.nwafu.edu.cn/tzgg/1da66fa6528a447b8a32f9526ed7edf8.htm",
        body: Some(r#"根据学校《关于开展2"#),
        attachments: 5,
    },
    Case {
        id: "dkxy",
        items: 20,
        first_title: r#"关于举办教职工“赏雪健步走”活动的通知"#,
        first_date: "2026-12-15",
        detail_url: "https://dkxy.nwafu.edu.cn/tzgg/01eb63eb1edc4af8be0b8f6b8307161a.htm",
        body: Some(r#"各学生班："#),
        attachments: 2,
    },
    Case {
        id: "cga",
        items: 20,
        first_title: r#"草业与草原学院2027年硕士研究生招生考试初试科目调整公告"#,
        first_date: "2026-05-07",
        detail_url: "https://cga.nwafu.edu.cn/xxfbB/tzggB/c205b0a1bfd745de84730e4ab5a6ddf7.htm",
        body: Some(r#"根据学校《关于开展2"#),
        attachments: 5,
    },
    Case {
        id: "dyxy",
        items: 10,
        first_title: r#"张涌院士家畜胚胎工程研究团队诚聘英才"#,
        first_date: "2024-07-22",
        detail_url: "https://dyxy.nwafu.edu.cn/tzgg/8883b537e5b64db09b2e2b39a7cef979.htm",
        body: Some(r#"各学生班："#),
        attachments: 3,
    },
    Case {
        id: "cf",
        items: 20,
        first_title: r#"关于秋季学期大学生第十五周政治理论学习的通知"#,
        first_date: "2026-12-15",
        detail_url: "https://cf.nwafu.edu.cn/tzgg/c32b5714807a4f0eb1270c2659de32cd.htm",
        body: None,
        attachments: 1,
    },
    Case {
        id: "ylxy",
        items: 20,
        first_title: r#"风景园林艺术学院2026年研究生指导教师招生资格年度补审名单公示"#,
        first_date: "2026-12-14",
        detail_url: "https://ylxy.nwafu.edu.cn/tzgg/0f49747bc74d455fb7beb0cc5f4b571c.htm",
        body: Some(r#"各指导老师、相关学生"#),
        attachments: 5,
    },
    Case {
        id: "zhxy",
        items: 18,
        first_title: r#"资源环境学院2027年博士研究生招生“申请－审核”制工作实施细则"#,
        first_date: "2026-11-19",
        detail_url: "https://zhxy.nwafu.edu.cn/tzgg/a384a51bd21f47ecbd3e7ba26ab1665b.htm",
        body: Some(r#"为拓宽研究生学术视野"#),
        attachments: 3,
    },
    Case {
        id: "iswc",
        items: 15,
        first_title: r#"关于举办“从应对干旱到增强抗旱韧性：统筹旱地农业中的土壤、水资源与粮食安全”学术报告的通知"#,
        first_date: "2026-12-14",
        detail_url: "https://iswc.cas.cn/xwdt/tzgg_171981/202612/t20261209_8322981.html",
        body: Some(r#"各系（室）、全体教师"#),
        attachments: 2,
    },
    Case {
        id: "sjxy",
        items: 20,
        first_title: r#"西北农林科技大学水建学院“李仪祉基金”倡议书"#,
        first_date: "2024-04-20",
        detail_url: "https://sjxy.nwafu.edu.cn/tzggB/e1db82585db14c8e9ad519cf9db6146d.htm",
        body: Some(r#"经个人申报、小组评议"#),
        attachments: 0,
    },
    Case {
        id: "cmee",
        items: 20,
        first_title: r#"关于完成实验室安全“应知应会”测试的通知"#,
        first_date: "2026-12-14",
        detail_url: "https://cmee.nwafu.edu.cn/xwzx/xytz/10fdd3fb2be34328a753f832d07edb00.htm",
        body: Some(r#"各学生班："#),
        attachments: 3,
    },
    Case {
        id: "cie",
        items: 20,
        first_title: r#"【诚聘海内外优秀人才】"#,
        first_date: "2023-04-20",
        detail_url: "https://cie.nwafu.edu.cn/dtytz/tzgg/b335d5b8e9d5471aa21b8b0108d3e9a3.htm",
        body: Some(r#"各学生班："#),
        attachments: 2,
    },
    Case {
        id: "air",
        items: 6,
        first_title: r#"关于西北农林科技大学第十次学生代表大会、研究生代表大会人工智能与机器人学院代表的公示"#,
        first_date: "2026-11-25",
        detail_url: "https://air.nwafu.edu.cn/tzgg/adf1f8d16f1b478686b17acc59af1de1.htm",
        body: Some(r#"根据我校《关于做好2"#),
        attachments: 4,
    },
    Case {
        id: "food",
        items: 20,
        first_title: r#"关于开展2026年秋研究生课程授课质量评价工作的通知"#,
        first_date: "2026-12-11",
        detail_url: "https://food.nwafu.edu.cn/zhdt/xytz/c2c79297bed84e168b6df0708827daf3.htm",
        body: Some(r#"慕尼黑工业大学（亚洲"#),
        attachments: 0,
    },
    Case {
        id: "wine",
        items: 10,
        first_title: r#"转：西北农林科技大学诚邀您申报海外优青"#,
        first_date: "2026-03-10",
        detail_url: "https://wine.nwafu.edu.cn/xydt/tzgg/xytzgg/6cfc494eead2410ca53469ecf1aed54d.htm",
        body: Some(r#"各位研究生导师："#),
        attachments: 0,
    },
    Case {
        id: "life",
        items: 20,
        first_title: r#"关于开展警示教育的通知"#,
        first_date: "2026-12-15",
        detail_url: "https://life.nwafu.edu.cn/tzgg/62b7458d73c044679435f725fc9752dc.htm",
        body: Some(r#"各学生班："#),
        attachments: 2,
    },
    Case {
        id: "lxy",
        items: 20,
        first_title: r#"理学院关于2027年全国硕士研究生招生考试初试科目调整的通知"#,
        first_date: "2026-05-07",
        detail_url: "https://lxy.nwafu.edu.cn/tzggxy/0fcaa57d36144729bcde8384a956a389.htm",
        body: None,
        attachments: 3,
    },
    Case {
        id: "hxyyxy",
        items: 20,
        first_title: r#"关于开展2026年度筑梦奖学金评定工作的通知"#,
        first_date: "2026-12-10",
        detail_url: "https://hxyyxy.nwafu.edu.cn/tzggxyB/ddce59ea8bf244ac9115d741954b0d26.htm",
        body: Some(r#"各学生班："#),
        attachments: 2,
    },
    Case {
        id: "cem",
        items: 20,
        first_title: r#"西北农林科技大学经济管理学院农林经济管理博士后流动站研究人员招聘公告"#,
        first_date: "2026-07-25",
        detail_url: "https://cem.nwafu.edu.cn/tzgg/8abd46755f0147bb80615aea32124ac7.htm",
        body: Some(r#"各本科生班："#),
        attachments: 2,
    },
    Case {
        id: "ch",
        items: 20,
        first_title: r#"人文社会发展学院关于开展2026年度筑梦奖学金评定工作的通知"#,
        first_date: "2026-12-10",
        detail_url: "https://ch.nwafu.edu.cn/tzgg/2440563958134054b5fa0e845cb0339b.htm",
        body: Some(r#"各学生班："#),
        attachments: 2,
    },
    Case {
        id: "iipe",
        items: 20,
        first_title: r#"关于举办“中国共产党逐梦中国式现代化的百年历程及青年学生的使命自觉”学术报告的通知"#,
        first_date: "2026-12-07",
        detail_url: "https://iipe.nwafu.edu.cn/xxfw/tzgg/e812286c08714add999cac820a098e90.htm",
        body: Some(r#"报告题目：中国共产党"#),
        attachments: 0,
    },
    Case {
        id: "fld",
        items: 10,
        first_title: r#"关于开展第十五周教职工政治理论学习的通知"#,
        first_date: "2026-12-15",
        detail_url: "https://fld.nwafu.edu.cn/tzgg/9af9aaac27fd4b84b331a641eeae1355.htm",
        body: Some(r#"根据学校《关于开展2"#),
        attachments: 0,
    },
    Case {
        id: "is",
        items: 20,
        first_title: r#"关于组织收看纪录片 《沃土育华章 丝路启新程》的通知"#,
        first_date: "2026-12-09",
        detail_url: "https://is.nwafu.edu.cn/tzgg/9c459549324f49c1ab85a7efd504cc35.htm",
        body: None,
        attachments: 1,
    },
    Case {
        id: "mc",
        items: 20,
        first_title: r#"梅西学院关于启动2027年大学生创新创业 训练计划项目申报工作的通知"#,
        first_date: "2026-11-30",
        detail_url: "https://mc.nwafu.edu.cn/xxfb/tzgg/6a35be03467840ecb099303bab9ec242.htm",
        body: Some(r#"各位指导老师及同学："#),
        attachments: 1,
    },
    Case {
        id: "tyb",
        items: 20,
        first_title: r#"西北农林科技大学2026年大学生跳绳比赛竞赛规程"#,
        first_date: "2026-12-02",
        detail_url: "https://tyb.nwafu.edu.cn/tzgg/4ace6e42579342d384e190ea1de53d77.htm",
        body: Some(r#"各学院："#),
        attachments: 1,
    },
    Case {
        id: "cjxy",
        items: 20,
        first_title: r#"西北农林科技大学乡村产业振兴带头人“头雁”培育成果展（202609210006-GZJ2610）结果公告"#,
        first_date: "2026-10-09",
        detail_url: "https://cjxy.nwafu.edu.cn/tzgg/9d494a181c224f78bb994f6f37efa463.htm",
        body: Some(r#"相关教学点："#),
        attachments: 2,
    },
    Case {
        id: "zhsz",
        items: 20,
        first_title: r#"关于召开《生涯规划与职业发展》课程备课会的通知"#,
        first_date: "2026-09-29",
        detail_url: "https://zhsz.nwafu.edu.cn/tzgg/e600db01aec34c2381a874e35b3256ac.htm",
        body: Some(r#"各相关教师："#),
        attachments: 0,
    },
];

fn fixture(id: &str, file: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{id}/{file}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn every_source_has_a_case() {
    let c = Catalog::builtin().unwrap();
    let ids: BTreeSet<_> = c.specs().iter().map(|s| s.source.id.as_str()).collect();
    let cases: BTreeSet<_> = CASES.iter().map(|c| c.id).collect();
    assert_eq!(ids, cases);
    assert_eq!(CASES.len(), cases.len());
}

#[test]
fn sources_parse_their_fixtures() {
    let catalog = Catalog::builtin().unwrap();
    for case in CASES {
        let id = case.id;
        let spec = catalog.get(id).unwrap();

        let items = parse::list(&fixture(id, "list.htm"), spec.list_url(), spec.rules());
        assert_eq!(items.len(), case.items, "{id}: item count");
        assert_eq!(items[0].title, case.first_title, "{id}: first title");
        assert_eq!(
            items[0].published.to_string(),
            case.first_date,
            "{id}: first date"
        );
        for i in &items {
            assert!(!i.title.is_empty(), "{id}: empty title for {}", i.url);
            assert!(
                !i.title.starts_with(&i.published.to_string()),
                "{id}: date leaked into title {:?}",
                i.title
            );
        }

        let url = Url::parse(case.detail_url).unwrap();
        let d = parse::detail(&fixture(id, "detail.htm"), &url, spec.rules());
        match (case.body, d.body.as_deref()) {
            (None, None) => {}
            (Some(want), Some(got)) => {
                assert!(got.contains(want), "{id}: body {got:?}");
                for meta in ["发布日期：", "发布时间：", "浏览次数"] {
                    assert!(!got.contains(meta), "{id}: body leaks {meta}");
                }
            }
            (want, got) => panic!("{id}: body expected {want:?}, got {got:?}"),
        }
        assert_eq!(d.attachments.len(), case.attachments, "{id}: attachments");
    }
}
