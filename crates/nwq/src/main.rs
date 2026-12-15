//! The `nwq` command-line interface.

use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;

use anyhow::{Context, anyhow, bail};
use chrono::{Local, Months, NaiveDate, SecondsFormat, Utc};
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use directories::ProjectDirs;
use nwq_core::{PartialDate, Query, SourceKind, Term};
use nwq_crawl::Catalog;
use nwq_crawl::crawl::{CrawlOptions, Event, crawl};
use nwq_crawl::fetch::HttpFetcher;
use nwq_store::{Record, SearchOptions, Sort, Store};

mod argv;
mod render;
mod sync;

#[derive(Parser)]
#[command(name = "nwq", version, about = "西北农林科技大学通知公告检索工具")]
struct Cli {
    /// 索引文件路径（默认在用户数据目录）
    #[arg(long, global = true, env = "NWQ_DB", value_name = "PATH")]
    db: Option<PathBuf>,
    /// 何时使用颜色
    #[arg(
        long,
        global = true,
        value_enum,
        default_value_t = ColorChoice::Auto,
        value_name = "WHEN"
    )]
    color: ColorChoice,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 检索通知公告
    #[command(visible_alias = "s")]
    Search(SearchArgs),
    /// 显示通知全文与附件
    Show(IdArgs),
    /// 在浏览器中打开通知原文
    Open(IdArgs),
    /// 列出已收录的来源
    Sources(SourcesArgs),
    /// 下载最新的预构建索引
    Sync(SyncArgs),
    /// 抓取来源并更新本地索引（维护者使用）
    Crawl(CrawlArgs),
    /// 显示本地索引状态
    Status,
}

#[derive(Args)]
struct SyncArgs {
    /// 索引发布地址：包含 manifest.json 与 index.sqlite.zst 的目录 URL
    #[arg(long, env = "NWQ_INDEX_URL", value_name = "URL", default_value = sync::DEFAULT_INDEX_URL)]
    url: String,
    /// 跳过“已是最新”检查，总是重新下载
    #[arg(long)]
    force: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum ColorChoice {
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SortArg {
    Date,
    Relevance,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Table,
    Json,
    Jsonl,
    Url,
}

#[derive(Args)]
struct IdArgs {
    /// 通知 ID（见 nwq search 输出）
    id: i64,
}

#[derive(Args)]
struct SourcesArgs {
    /// 只列出指定类型（可重复）：school/department/college 或 学校/部门/学院
    #[arg(long, value_name = "KIND")]
    kind: Vec<SourceKind>,
}

#[derive(Args)]
struct SearchArgs {
    /// 检索式，多个参数以空格拼接，语法见 docs/design.md 第 6 节
    #[arg(value_name = "QUERY")]
    query: Vec<String>,
    /// 只看指定来源：id 或名称子串（可重复，多个之间为“或”）
    #[arg(long = "src", value_name = "SRC")]
    src: Vec<String>,
    /// 只看指定类型（可重复）：school/department/college 或 学校/部门/学院
    #[arg(long, value_name = "KIND")]
    kind: Vec<SourceKind>,
    /// 只看该日期及之后发布的：YYYY、YYYY-MM 或 YYYY-MM-DD
    #[arg(long, value_name = "DATE")]
    since: Option<PartialDate>,
    /// 只看该日期及之前发布的
    #[arg(long, value_name = "DATE")]
    until: Option<PartialDate>,
    /// 最多显示条数，0 表示不限
    #[arg(short = 'n', long, value_name = "N", default_value_t = 20)]
    limit: u32,
    /// 排序方式
    #[arg(long, value_enum, default_value_t = SortArg::Date)]
    sort: SortArg,
    /// 输出格式
    #[arg(long, value_enum, default_value_t = Format::Table)]
    format: Format,
}

#[derive(Args)]
struct CrawlArgs {
    /// 只抓取指定来源（可重复）
    #[arg(long = "src", value_name = "ID")]
    src: Vec<String>,
    /// 忽略增量停止规则，重新抓取所有页面与详情
    #[arg(long)]
    full: bool,
    /// 只收录该日期及之后发布的通知：YYYY、YYYY-MM 或 YYYY-MM-DD（默认四年前的今天）
    #[arg(long, value_name = "DATE", value_parser = parse_since)]
    since: Option<NaiveDate>,
    /// 每个来源最多抓取的列表页数
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    max_pages: Option<u32>,
}

fn parse_since(s: &str) -> Result<NaiveDate, String> {
    s.parse::<PartialDate>()
        .map(|d| d.first_day())
        .map_err(|e| e.to_string())
}

fn db_path(given: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    if let Some(p) = given {
        return Ok(p);
    }
    match ProjectDirs::from("", "", "nwq") {
        Some(d) => Ok(d.data_dir().join("index.sqlite")),
        None => bail!("无法确定数据目录，请用 --db 或 NWQ_DB 指定索引路径"),
    }
}

fn run_crawl(db: PathBuf, args: CrawlArgs) -> anyhow::Result<ExitCode> {
    let since = match args.since {
        Some(d) => d,
        None => Local::now()
            .date_naive()
            .checked_sub_months(Months::new(48))
            .context("无法计算默认起始日期")?,
    };
    if let Some(parent) = db.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建目录 {} 失败", parent.display()))?;
    }
    let store = Store::open(&db).with_context(|| format!("打开索引 {} 失败", db.display()))?;
    let catalog = Catalog::builtin()?;
    let selected = catalog.select(&args.src)?;
    let fetcher = HttpFetcher::new()?;
    let store = Mutex::new(store);
    let opts = CrawlOptions {
        full: args.full,
        since,
        max_pages: args.max_pages,
    };
    let on_event = |e: Event<'_>| match e {
        Event::Page {
            source,
            page,
            items,
        } => eprintln!("[{source}] 第 {page} 页：{items} 条"),
        Event::Warn { source, message } => eprintln!("[{source}] 警告：{message}"),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let reports = runtime.block_on(crawl(
        &fetcher, &store, &catalog, &selected, &opts, &on_event,
    ))?;

    let store = store.into_inner().unwrap_or_else(|e| e.into_inner());
    store.set_meta(
        "built_at",
        &Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
    )?;
    store.set_meta("nwq_version", env!("CARGO_PKG_VERSION"))?;
    store.set_meta("since", &since.format("%Y-%m-%d").to_string())?;

    let mut failed = false;
    for r in &reports {
        print!(
            "{}\t新增 {}\t更新 {}\t失败 {}",
            r.id, r.added, r.updated, r.failed
        );
        if let Some(e) = &r.error {
            failed = true;
            print!("\t错误：{e}");
        }
        println!();
    }
    Ok(if failed {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    })
}

pub(crate) fn human_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{} KB", bytes / 1024)
    }
}

fn open_existing(db: &Path) -> anyhow::Result<Store> {
    if !db.exists() {
        bail!(
            "索引不存在：{}，请先运行 nwq sync 或 nwq crawl",
            db.display()
        );
    }
    Store::open(db).with_context(|| format!("打开索引 {} 失败", db.display()))
}

fn run_status(db: PathBuf) -> anyhow::Result<ExitCode> {
    let store = open_existing(&db)?;
    let size = fs::metadata(&db)?.len();
    let st = store.status()?;
    let or_unknown = |v: Option<String>| v.unwrap_or_else(|| "未知".to_owned());
    println!("索引：{}（{}）", db.display(), human_size(size));
    println!("Schema：{}", st.schema_version);
    println!("构建时间：{}", or_unknown(st.built_at));
    println!("nwq 版本：{}", or_unknown(st.nwq_version));
    println!("收录起始：{}", or_unknown(st.since));
    println!("来源：{} 个", st.sources);
    println!(
        "通知：{} 条（含正文 {} 条）",
        st.notices, st.notices_with_body
    );
    println!("附件：{} 个", st.attachments);
    Ok(ExitCode::SUCCESS)
}

fn use_color(c: ColorChoice) -> bool {
    match c {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => {
            std::io::stdout().is_terminal()
                && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
        }
    }
}

/// Treats a closed pipe (`nwq s ... | head`) as success.
fn finish_output(r: std::io::Result<()>) -> anyhow::Result<ExitCode> {
    match r {
        Ok(()) => Ok(ExitCode::SUCCESS),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(ExitCode::SUCCESS),
        Err(e) => Err(e.into()),
    }
}

fn or_of(mut v: Vec<Query>) -> Query {
    if v.len() == 1 {
        v.remove(0)
    } else {
        Query::Or(v)
    }
}

fn run_search(db: PathBuf, args: SearchArgs, color: bool) -> anyhow::Result<ExitCode> {
    let parsed: Query = args
        .query
        .join(" ")
        .parse()
        .map_err(|e| anyhow!("检索式错误：{e}"))?;
    let mut parts = vec![parsed];
    if !args.src.is_empty() {
        parts.push(or_of(
            args.src
                .iter()
                .map(|s| Query::Term(Term::Source(s.clone())))
                .collect(),
        ));
    }
    if !args.kind.is_empty() {
        parts.push(or_of(
            args.kind
                .iter()
                .map(|k| Query::Term(Term::Kind(*k)))
                .collect(),
        ));
    }
    if let Some(d) = args.since {
        parts.push(Query::Term(Term::After(d.first_day())));
    }
    if let Some(d) = args.until {
        parts.push(Query::Term(Term::Before(d.last_day())));
    }
    let q = Query::And(parts);

    let store = open_existing(&db)?;
    let sort = match args.sort {
        SortArg::Date => Sort::Date,
        SortArg::Relevance => Sort::Relevance,
    };
    let limit = (args.limit > 0).then_some(args.limit);
    let res = store.search(&q, &SearchOptions { sort, limit })?;
    if sort == Sort::Relevance && !res.ranked {
        eprintln!("提示：检索式中没有 ≥3 字的正向检索词，无法按相关度排序，已按日期排序");
    }
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let r = match args.format {
        Format::Table => {
            let r = render::search_table(&mut out, &res.hits, color);
            if res.hits.is_empty() {
                eprintln!("没有匹配的通知");
            }
            if res.truncated {
                eprintln!("仅显示前 {} 条，可用 -n 调大（-n 0 显示全部）", args.limit);
            }
            r
        }
        Format::Json => render::search_json(&mut out, &res.hits, true),
        Format::Jsonl => render::search_json(&mut out, &res.hits, false),
        Format::Url => render::search_urls(&mut out, &res.hits),
    };
    finish_output(r)
}

fn load_record(db: &Path, id: i64) -> anyhow::Result<Record> {
    let store = open_existing(db)?;
    store.record(id)?.ok_or_else(|| anyhow!("通知 {id} 不存在"))
}

fn run_show(db: PathBuf, id: i64, color: bool) -> anyhow::Result<ExitCode> {
    let rec = load_record(&db, id)?;
    finish_output(render::show(&mut std::io::stdout().lock(), &rec, color))
}

fn run_open(db: PathBuf, id: i64) -> anyhow::Result<ExitCode> {
    let rec = load_record(&db, id)?;
    let url = rec.notice.url;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("拒绝打开非 http(s) 链接：{url}");
    }
    open::that_detached(&url).with_context(|| format!("无法打开浏览器，请手动访问 {url}"))?;
    eprintln!("正在打开 {url}");
    Ok(ExitCode::SUCCESS)
}

fn run_sources(db: PathBuf, args: SourcesArgs, color: bool) -> anyhow::Result<ExitCode> {
    let mut stats = open_existing(&db)?.source_stats()?;
    if !args.kind.is_empty() {
        stats.retain(|s| args.kind.contains(&s.source.kind));
    }
    if stats.is_empty() {
        eprintln!("索引中没有来源");
        return Ok(ExitCode::SUCCESS);
    }
    finish_output(render::sources_table(
        &mut std::io::stdout().lock(),
        &stats,
        color,
    ))
}

fn main() -> anyhow::Result<ExitCode> {
    let mut cmd = Cli::command();
    cmd.build();
    let cli = Cli::parse_from(argv::hoist_search_options(
        &cmd,
        std::env::args_os().collect(),
    ));
    let color = use_color(cli.color);
    match cli.command {
        Command::Crawl(args) => run_crawl(db_path(cli.db)?, args),
        Command::Status => run_status(db_path(cli.db)?),
        Command::Search(args) => run_search(db_path(cli.db)?, args, color),
        Command::Show(a) => run_show(db_path(cli.db)?, a.id, color),
        Command::Open(a) => run_open(db_path(cli.db)?, a.id),
        Command::Sources(a) => run_sources(db_path(cli.db)?, a, color),
        Command::Sync(a) => sync::run(&db_path(cli.db)?, &a.url, a.force),
    }
}
