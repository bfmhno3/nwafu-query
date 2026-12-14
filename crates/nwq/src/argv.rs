//! argv pre-processing: lets `nwq s` options appear anywhere among the query terms.
//!
//! Query terms may start with `-` (negation), which clap would reject as unknown flags.
//! Recognized `search` options are moved in front; everything else becomes the query,
//! passed after a `--` separator.

use std::ffi::OsString;

use clap::Command;

fn takes_value(arg: Option<&clap::Arg>) -> bool {
    arg.is_some_and(|a| a.get_action().takes_values())
}

/// `cmd` must be built (`Command::build`) so global args are propagated to subcommands.
pub fn hoist_search_options(cmd: &Command, args: Vec<OsString>) -> Vec<OsString> {
    let Some(strs) = args
        .iter()
        .map(|a| a.to_str())
        .collect::<Option<Vec<&str>>>()
    else {
        return args;
    };

    // Locate the subcommand token, skipping root options.
    let mut i = 1;
    while i < strs.len() {
        let t = strs[i];
        if let Some(long) = t.strip_prefix("--") {
            if long.is_empty() {
                return args;
            }
            let (name, has_eq) = match long.split_once('=') {
                Some((n, _)) => (n, true),
                None => (long, false),
            };
            let arg = cmd.get_arguments().find(|a| a.get_long() == Some(name));
            if !has_eq && takes_value(arg) {
                i += 1;
            }
        } else if t.len() > 1 && t.starts_with('-') {
            if t.chars().count() == 2 {
                let c = t.chars().nth(1);
                let arg = cmd.get_arguments().find(|a| a.get_short() == c);
                if takes_value(arg) {
                    i += 1;
                }
            }
        } else {
            break;
        }
        i += 1;
    }
    if i >= strs.len() {
        return args;
    }
    let Some(sc) = cmd.find_subcommand(strs[i]) else {
        return args;
    };
    if sc.get_name() != "search" {
        return args;
    }

    let mut options: Vec<OsString> = Vec::new();
    let mut query: Vec<OsString> = Vec::new();
    let mut j = i + 1;
    while j < strs.len() {
        let t = strs[j];
        if t == "--" {
            query.extend(args[j + 1..].iter().cloned());
            break;
        }
        let mut opt: Option<(bool, bool)> = None; // (matched, wants separate value)
        if let Some(long) = t.strip_prefix("--") {
            let (name, has_eq) = match long.split_once('=') {
                Some((n, _)) => (n, true),
                None => (long, false),
            };
            if let Some(a) = sc.get_arguments().find(|a| a.get_long() == Some(name)) {
                opt = Some((true, !has_eq && takes_value(Some(a))));
            }
        } else if t.len() > 1
            && t.starts_with('-')
            && let Some(c) = t.chars().nth(1)
            && let Some(a) = sc.get_arguments().find(|a| a.get_short() == Some(c))
        {
            opt = Some((true, t.chars().count() == 2 && takes_value(Some(a))));
        }
        match opt {
            Some((_, wants_value)) => {
                options.push(args[j].clone());
                if wants_value && j + 1 < strs.len() {
                    j += 1;
                    options.push(args[j].clone());
                }
            }
            None => query.push(args[j].clone()),
        }
        j += 1;
    }

    let mut out: Vec<OsString> = args[..=i].to_vec();
    out.extend(options);
    if !query.is_empty() {
        out.push("--".into());
        out.extend(query);
    }
    out
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser};

    use super::*;
    use crate::{Cli, Command as Cmd};

    fn run(argv: &[&str]) -> Vec<String> {
        let mut cmd = Cli::command();
        cmd.build();
        hoist_search_options(&cmd, argv.iter().map(OsString::from).collect())
            .into_iter()
            .map(|s| s.into_string().unwrap())
            .collect()
    }

    #[test]
    fn hoists_options_before_query() {
        let out = run(&[
            "nwq",
            "s",
            "奖学金",
            "-研究生",
            "--src",
            "cie",
            "-n",
            "5",
            "after:2026-09",
        ]);
        assert_eq!(
            out,
            [
                "nwq",
                "s",
                "--src",
                "cie",
                "-n",
                "5",
                "--",
                "奖学金",
                "-研究生",
                "after:2026-09"
            ]
        );
        let cli = Cli::try_parse_from(&out).unwrap();
        let Cmd::Search(a) = cli.command else {
            panic!("not search")
        };
        assert_eq!(a.query, ["奖学金", "-研究生", "after:2026-09"]);
        assert_eq!(a.src, ["cie"]);
        assert_eq!(a.limit, 5);
    }

    #[test]
    fn skips_root_options() {
        assert_eq!(
            run(&["nwq", "--db", "x.sqlite", "search", "a", "--sort=relevance"]),
            [
                "nwq",
                "--db",
                "x.sqlite",
                "search",
                "--sort=relevance",
                "--",
                "a"
            ]
        );
    }

    #[test]
    fn attached_short_value_and_double_dash() {
        assert_eq!(
            run(&["nwq", "s", "-n5", "a"]),
            ["nwq", "s", "-n5", "--", "a"]
        );
        assert_eq!(
            run(&["nwq", "s", "a", "--", "-n"]),
            ["nwq", "s", "--", "a", "-n"]
        );
    }

    #[test]
    fn other_commands_unchanged() {
        assert_eq!(
            run(&["nwq", "crawl", "--src", "cie"]),
            ["nwq", "crawl", "--src", "cie"]
        );
    }

    #[test]
    fn no_separator_without_query() {
        assert_eq!(
            run(&["nwq", "s", "--kind", "college"]),
            ["nwq", "s", "--kind", "college"]
        );
    }
}
