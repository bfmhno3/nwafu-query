//! Output formatting. Fetched text is untrusted: control characters never reach the terminal.

use std::io::{self, Write};

use comfy_table::presets::NOTHING;
use comfy_table::{
    Attribute, Cell, CellAlignment, ColumnConstraint, ContentArrangement, Row, Table,
};
use nwq_store::{Hit, Record, SourceStat};
use serde::Serialize;

/// Single-line text: whitespace controls become spaces, other controls are dropped.
pub fn one_line(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// Multi-line text: keeps `\n`, tabs become spaces, other controls are dropped.
pub fn multi_line(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\n' => Some('\n'),
            '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

fn bold(s: &str, color: bool) -> String {
    if color {
        format!("\x1b[1m{s}\x1b[0m")
    } else {
        s.to_owned()
    }
}

fn new_table(header: &[&str], color: bool) -> Table {
    let mut table = Table::new();
    table
        .load_style(NOTHING)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_truncation_indicator("…");
    let cells: Vec<Cell> = header
        .iter()
        .map(|h| {
            let c = Cell::new(h);
            if color {
                c.add_attribute(Attribute::Bold)
            } else {
                c
            }
        })
        .collect();
    table.set_header(cells);
    if color {
        table.enforce_styling();
    }
    table
}

fn data_row(cells: Vec<Cell>) -> Row {
    let mut row = Row::from(cells);
    row.max_height(1);
    row
}

pub fn search_table(out: &mut impl Write, hits: &[Hit], color: bool) -> io::Result<()> {
    let mut table = new_table(&["ID", "日期", "来源", "标题", "附件"], color);
    for h in hits {
        let sources = h
            .sources
            .iter()
            .map(|s| one_line(&s.name))
            .collect::<Vec<_>>()
            .join("、");
        let atts = if h.attachments.is_empty() {
            String::new()
        } else {
            h.attachments.len().to_string()
        };
        table.add_row(data_row(vec![
            Cell::new(h.id).set_alignment(CellAlignment::Right),
            Cell::new(h.published.format("%Y-%m-%d")),
            Cell::new(sources),
            Cell::new(one_line(&h.title)),
            Cell::new(atts).set_alignment(CellAlignment::Right),
        ]));
    }
    for col in [0, 1, 4] {
        if let Some(c) = table.column_mut(col) {
            c.set_constraint(ColumnConstraint::ContentWidth);
        }
    }
    writeln!(out, "{table}")
}

#[derive(Serialize)]
struct SourceJson<'a> {
    id: &'a str,
    name: &'a str,
}

#[derive(Serialize)]
struct AttachmentJson<'a> {
    name: &'a str,
    url: &'a str,
    ext: Option<&'a str>,
}

#[derive(Serialize)]
struct HitJson<'a> {
    id: i64,
    title: &'a str,
    published: String,
    url: &'a str,
    author: Option<&'a str>,
    origin: Option<&'a str>,
    sources: Vec<SourceJson<'a>>,
    attachments: Vec<AttachmentJson<'a>>,
}

fn hit_json(h: &Hit) -> HitJson<'_> {
    HitJson {
        id: h.id,
        title: &h.title,
        published: h.published.format("%Y-%m-%d").to_string(),
        url: &h.url,
        author: h.author.as_deref(),
        origin: h.origin.as_deref(),
        sources: h
            .sources
            .iter()
            .map(|s| SourceJson {
                id: &s.id,
                name: &s.name,
            })
            .collect(),
        attachments: h
            .attachments
            .iter()
            .map(|a| AttachmentJson {
                name: &a.name,
                url: &a.url,
                ext: a.ext.as_deref(),
            })
            .collect(),
    }
}

/// `pretty` = one JSON array; otherwise JSON Lines.
pub fn search_json(out: &mut impl Write, hits: &[Hit], pretty: bool) -> io::Result<()> {
    if pretty {
        let v: Vec<HitJson> = hits.iter().map(hit_json).collect();
        serde_json::to_writer_pretty(&mut *out, &v)?;
        writeln!(out)
    } else {
        for h in hits {
            serde_json::to_writer(&mut *out, &hit_json(h))?;
            writeln!(out)?;
        }
        Ok(())
    }
}

pub fn search_urls(out: &mut impl Write, hits: &[Hit]) -> io::Result<()> {
    for h in hits {
        writeln!(out, "{}", h.url)?;
    }
    Ok(())
}

pub fn show(out: &mut impl Write, r: &Record, color: bool) -> io::Result<()> {
    let n = &r.notice;
    writeln!(out, "{}", bold(&one_line(&n.title), color))?;
    writeln!(
        out,
        "{}{}",
        bold("日期：", color),
        n.published.format("%Y-%m-%d")
    )?;
    let sources = r
        .sources
        .iter()
        .map(|s| one_line(&s.name))
        .collect::<Vec<_>>()
        .join("、");
    writeln!(out, "{}{}", bold("来源：", color), sources)?;
    if let Some(a) = &n.author {
        writeln!(out, "{}{}", bold("作者：", color), one_line(a))?;
    }
    if let Some(o) = &n.origin {
        writeln!(out, "{}{}", bold("发布单位：", color), one_line(o))?;
    }
    writeln!(out, "{}{}", bold("链接：", color), n.url)?;
    writeln!(out)?;
    match &n.body {
        Some(b) => writeln!(out, "{}", multi_line(b))?,
        None => writeln!(out, "未抓取到正文，可用 nwq open {} 查看原文", r.id)?,
    }
    if !n.attachments.is_empty() {
        writeln!(out)?;
        writeln!(
            out,
            "{}",
            bold(&format!("附件（{}）：", n.attachments.len()), color)
        )?;
        for a in &n.attachments {
            writeln!(out, "  {}  {}", one_line(&a.name), a.url)?;
        }
    }
    Ok(())
}

pub fn sources_table(out: &mut impl Write, stats: &[SourceStat], color: bool) -> io::Result<()> {
    let mut table = new_table(&["ID", "名称", "类型", "通知", "最近发布"], color);
    for s in stats {
        table.add_row(data_row(vec![
            Cell::new(one_line(&s.source.id)),
            Cell::new(one_line(&s.source.name)),
            Cell::new(s.source.kind.label()),
            Cell::new(s.notices).set_alignment(CellAlignment::Right),
            Cell::new(
                s.latest
                    .map_or_else(|| "—".to_owned(), |d| d.format("%Y-%m-%d").to_string()),
            ),
        ]));
    }
    writeln!(out, "{table}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_controls() {
        assert_eq!(one_line("a\x1b[31mb\nc\td"), "a[31mb c d");
        assert_eq!(multi_line("a\x1b[2Jb\nc\td\r"), "a[2Jb\nc d");
    }
}
