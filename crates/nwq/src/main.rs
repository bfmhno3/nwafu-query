//! The `nwq` command-line interface.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;

use anyhow::{Context, bail};
use chrono::{Local, Months, NaiveDate, SecondsFormat, Utc};
use clap::{Args, Parser, Subcommand};
use directories::ProjectDirs;
use nwq_core::PartialDate;
use nwq_crawl::Catalog;
use nwq_crawl::crawl::{CrawlOptions, Event, crawl};
use nwq_crawl::fetch::HttpFetcher;
use nwq_store::Store;

#[derive(Parser)]
#[command(name = "nwq", version, about = "西北农林科技大学通知公告检索工具")]
struct Cli {
    /// 索引文件路径（默认在用户数据目录）
    #[arg(long, global = true, env = "NWQ_DB", value_name = "PATH")]
    db: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 检索通知公告
    #[command(visible_alias = "s")]
    Search,
    /// 显示通知全文与附件
    Show,
    /// 在浏览器中打开通知原文
    Open,
    /// 列出已收录的来源
    Sources,
    /// 下载最新的预构建索引
    Sync,
    /// 抓取来源并更新本地索引（维护者使用）
    Crawl(CrawlArgs),
    /// 显示本地索引状态
    Status,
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

fn human_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{} KB", bytes / 1024)
    }
}

fn run_status(db: PathBuf) -> anyhow::Result<ExitCode> {
    if !db.exists() {
        bail!(
            "索引不存在：{}，请先运行 nwq sync 或 nwq crawl",
            db.display()
        );
    }
    let size = fs::metadata(&db)?.len();
    let st = Store::open(&db)
        .with_context(|| format!("打开索引 {} 失败", db.display()))?
        .status()?;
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

fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    let name = match cli.command {
        Command::Crawl(args) => return run_crawl(db_path(cli.db)?, args),
        Command::Status => return run_status(db_path(cli.db)?),
        Command::Search => "search",
        Command::Show => "show",
        Command::Open => "open",
        Command::Sources => "sources",
        Command::Sync => "sync",
    };
    bail!("`nwq {name}` 尚未实现，见 docs/design.md 的路线图")
}
