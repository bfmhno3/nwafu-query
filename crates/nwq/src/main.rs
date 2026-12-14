//! The `nwq` command-line interface.

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "nwq", version, about = "西北农林科技大学通知公告检索工具")]
struct Cli {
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
    Crawl,
    /// 显示本地索引状态
    Status,
}

fn main() -> anyhow::Result<()> {
    let name = match Cli::parse().command {
        Command::Search => "search",
        Command::Show => "show",
        Command::Open => "open",
        Command::Sources => "sources",
        Command::Sync => "sync",
        Command::Crawl => "crawl",
        Command::Status => "status",
    };
    anyhow::bail!("`nwq {name}` 尚未实现，见 docs/design.md 的路线图")
}
