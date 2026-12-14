//! The nwq query language: string → AST. See docs/design.md §6.

use std::str::FromStr;

use chrono::NaiveDate;

use crate::{DateError, KindError, PartialDate, SourceKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    /// `And(vec![])` matches everything.
    And(Vec<Query>),
    /// Always at least two children when produced by the parser.
    Or(Vec<Query>),
    Not(Box<Query>),
    Term(Term),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextField {
    Any,
    Title,
    Body,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Term {
    /// Substring; `Any` = title + body + attachment names.
    Text {
        field: TextField,
        text: String,
    },
    /// `Any` = title + body (not attachment names).
    Regex {
        field: TextField,
        pattern: String,
    },
    /// Lowercase, without the leading dot.
    Ext(String),
    /// Raw value: source id or name substring.
    Source(String),
    Kind(SourceKind),
    /// Published on or after.
    After(NaiveDate),
    /// Published on or before.
    Before(NaiveDate),
    HasAttachment,
}

#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    #[error("缺少右括号 )")]
    UnclosedParen,
    #[error("多余的右括号 )")]
    UnexpectedCloseParen,
    #[error("括号内没有检索项")]
    EmptyGroup,
    #[error("OR 两侧都需要检索项")]
    DanglingOr,
    #[error("“-” 后需紧跟检索项")]
    DanglingMinus,
    #[error("引号未闭合")]
    UnclosedQuote,
    #[error("引号内为空")]
    EmptyPhrase,
    #[error("正则缺少结尾的 /")]
    UnclosedRegex,
    #[error("正则为空")]
    EmptyRegex,
    #[error("字段 {0}: 缺少值")]
    MissingValue(String),
    #[error("字段 {0}: 不支持正则")]
    RegexNotAllowed(String),
    #[error("has: 只支持 attachment，而不是 {0:?}")]
    InvalidHas(String),
    #[error(transparent)]
    Kind(#[from] KindError),
    #[error(transparent)]
    Date(#[from] DateError),
}

enum Value {
    Text(String),
    Regex(String),
}

struct Parser {
    c: Vec<char>,
    i: usize,
}

fn is_terminator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | ')' | '"' | '|')
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn peek_at(&self, off: usize) -> Option<char> {
        self.c.get(self.i + off).copied()
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }

    /// Length in chars of an OR token at the cursor, if any.
    fn or_token_len(&self) -> Option<usize> {
        match self.peek()? {
            '|' => Some(1),
            'O' if self.peek_at(1) == Some('R') && self.peek_at(2).is_none_or(is_terminator) => {
                Some(2)
            }
            _ => None,
        }
    }

    fn or(&mut self) -> Result<Query, QueryError> {
        let mut branches: Vec<Vec<Query>> = Vec::new();
        loop {
            let units = self.and()?;
            branches.push(units);
            match self.or_token_len() {
                Some(n) => self.i += n,
                None => break,
            }
        }
        if branches.len() == 1 {
            return Ok(flatten_and(branches.remove(0)));
        }
        if branches.iter().any(Vec::is_empty) {
            return Err(QueryError::DanglingOr);
        }
        Ok(Query::Or(branches.into_iter().map(flatten_and).collect()))
    }

    fn and(&mut self) -> Result<Vec<Query>, QueryError> {
        let mut units = Vec::new();
        loop {
            self.skip_ws();
            if self.peek().is_none_or(|c| c == ')') || self.or_token_len().is_some() {
                return Ok(units);
            }
            units.push(self.unary()?);
        }
    }

    fn unary(&mut self) -> Result<Query, QueryError> {
        if self.peek() == Some('-') {
            if self
                .peek_at(1)
                .is_none_or(|c| c.is_whitespace() || c == ')' || c == '|')
            {
                return Err(QueryError::DanglingMinus);
            }
            self.i += 1;
            return Ok(Query::Not(Box::new(self.primary()?)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Query, QueryError> {
        if self.peek() == Some('(') {
            self.i += 1;
            let q = self.or()?;
            if self.peek() != Some(')') {
                return Err(QueryError::UnclosedParen);
            }
            self.i += 1;
            if matches!(&q, Query::And(v) if v.is_empty()) {
                return Err(QueryError::EmptyGroup);
            }
            return Ok(q);
        }

        // Field prefix: `[A-Za-z]+:`.
        let mut j = self.i;
        while self.c.get(j).is_some_and(char::is_ascii_alphabetic) {
            j += 1;
        }
        if j > self.i && self.c.get(j) == Some(&':') {
            let name: String = self.c[self.i..j].iter().collect::<String>().to_lowercase();
            let known = matches!(
                name.as_str(),
                "title"
                    | "t"
                    | "body"
                    | "b"
                    | "file"
                    | "f"
                    | "ext"
                    | "src"
                    | "kind"
                    | "after"
                    | "before"
                    | "has"
            );
            if known {
                self.i = j + 1;
                if self
                    .peek()
                    .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | ')' | '|'))
                {
                    return Err(QueryError::MissingValue(name));
                }
                let value = self.value()?;
                return build_term(&name, value);
            }
        }
        let value = self.value()?;
        build_term("", value)
    }

    fn value(&mut self) -> Result<Value, QueryError> {
        match self.peek() {
            Some('"') => {
                self.i += 1;
                let start = self.i;
                while self.peek().is_some_and(|c| c != '"') {
                    self.i += 1;
                }
                if self.peek().is_none() {
                    return Err(QueryError::UnclosedQuote);
                }
                let s: String = self.c[start..self.i].iter().collect();
                self.i += 1;
                if s.is_empty() {
                    return Err(QueryError::EmptyPhrase);
                }
                Ok(Value::Text(s))
            }
            Some('/') => {
                self.i += 1;
                let mut s = String::new();
                loop {
                    match self.peek() {
                        None => return Err(QueryError::UnclosedRegex),
                        Some('/') => {
                            self.i += 1;
                            break;
                        }
                        Some('\\') => match self.peek_at(1) {
                            Some('/') => {
                                s.push('/');
                                self.i += 2;
                            }
                            Some(x) => {
                                s.push('\\');
                                s.push(x);
                                self.i += 2;
                            }
                            None => return Err(QueryError::UnclosedRegex),
                        },
                        Some(c) => {
                            s.push(c);
                            self.i += 1;
                        }
                    }
                }
                if s.is_empty() {
                    return Err(QueryError::EmptyRegex);
                }
                Ok(Value::Regex(s))
            }
            _ => {
                let start = self.i;
                while self.peek().is_some_and(|c| !is_terminator(c)) {
                    self.i += 1;
                }
                Ok(Value::Text(self.c[start..self.i].iter().collect()))
            }
        }
    }
}

fn flatten_and(mut units: Vec<Query>) -> Query {
    if units.len() == 1 {
        units.remove(0)
    } else {
        Query::And(units)
    }
}

fn build_term(name: &str, value: Value) -> Result<Query, QueryError> {
    let field = match name {
        "" => Some(TextField::Any),
        "title" | "t" => Some(TextField::Title),
        "body" | "b" => Some(TextField::Body),
        "file" | "f" => Some(TextField::File),
        _ => None,
    };
    if let Some(field) = field {
        return Ok(Query::Term(match value {
            Value::Text(text) => Term::Text { field, text },
            Value::Regex(pattern) => Term::Regex { field, pattern },
        }));
    }
    let v = match value {
        Value::Text(v) => v,
        Value::Regex(_) => return Err(QueryError::RegexNotAllowed(name.to_owned())),
    };
    let term = match name {
        "ext" => {
            let e = v.strip_prefix('.').unwrap_or(&v).to_ascii_lowercase();
            if e.is_empty() {
                return Err(QueryError::MissingValue("ext".to_owned()));
            }
            Term::Ext(e)
        }
        "src" => Term::Source(v),
        "kind" => Term::Kind(v.parse::<SourceKind>()?),
        "after" => Term::After(v.parse::<PartialDate>()?.first_day()),
        "before" => Term::Before(v.parse::<PartialDate>()?.last_day()),
        "has" => {
            if v.eq_ignore_ascii_case("attachment") {
                Term::HasAttachment
            } else {
                return Err(QueryError::InvalidHas(v));
            }
        }
        _ => unreachable!("field names are validated by the caller"),
    };
    Ok(Query::Term(term))
}

impl FromStr for Query {
    type Err = QueryError;

    fn from_str(s: &str) -> Result<Self, QueryError> {
        let mut p = Parser {
            c: s.chars().collect(),
            i: 0,
        };
        let q = p.or()?;
        if p.peek().is_some() {
            return Err(QueryError::UnexpectedCloseParen);
        }
        Ok(q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Query {
        s.parse().unwrap()
    }

    fn err(s: &str) -> QueryError {
        s.parse::<Query>().unwrap_err()
    }

    fn w(text: &str) -> Query {
        f(TextField::Any, text)
    }

    fn f(field: TextField, text: &str) -> Query {
        Query::Term(Term::Text {
            field,
            text: text.to_owned(),
        })
    }

    fn not(q: Query) -> Query {
        Query::Not(Box::new(q))
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn design_examples() {
        assert_eq!(
            p("奖学金 -研究生 after:2026-09"),
            Query::And(vec![
                w("奖学金"),
                not(w("研究生")),
                Query::Term(Term::After(d(2026, 9, 1)))
            ])
        );
        assert_eq!(
            p("t:推免 OR t:保研"),
            Query::Or(vec![
                f(TextField::Title, "推免"),
                f(TextField::Title, "保研")
            ])
        );
        assert_eq!(
            p("ext:xlsx 名单"),
            Query::And(vec![Query::Term(Term::Ext("xlsx".into())), w("名单")])
        );
        assert_eq!(
            p("/第[一二三]轮/ src:jiaowu"),
            Query::And(vec![
                Query::Term(Term::Regex {
                    field: TextField::Any,
                    pattern: "第[一二三]轮".into()
                }),
                Query::Term(Term::Source("jiaowu".into())),
            ])
        );
    }

    #[test]
    fn precedence_groups_and_pipe() {
        assert_eq!(
            p("a b OR c"),
            Query::Or(vec![Query::And(vec![w("a"), w("b")]), w("c")])
        );
        assert_eq!(
            p("a (b OR c)"),
            Query::And(vec![w("a"), Query::Or(vec![w("b"), w("c")])])
        );
        assert_eq!(p("a|b"), Query::Or(vec![w("a"), w("b")]));
        assert_eq!(p("-(a b)"), not(Query::And(vec![w("a"), w("b")])));
        assert_eq!(p("--x"), not(w("-x")));
    }

    #[test]
    fn phrases_and_regex() {
        assert_eq!(p("body:\"线上 提交\""), f(TextField::Body, "线上 提交"));
        assert_eq!(
            p(r"t:/a\/b c/"),
            Query::Term(Term::Regex {
                field: TextField::Title,
                pattern: "a/b c".into()
            })
        );
        assert_eq!(p("\"ab\"c"), Query::And(vec![w("ab"), w("c")]));
    }

    #[test]
    fn words() {
        assert_eq!(p("T:x"), f(TextField::Title, "x"));
        assert_eq!(p("foo:bar"), w("foo:bar"));
        assert_eq!(p("http://x"), w("http://x"));
        assert_eq!(p("or"), w("or"));
        assert_eq!(p("ORANGE"), w("ORANGE"));
        assert_eq!(p("t：x"), w("t：x"));
    }

    #[test]
    fn typed_fields() {
        assert_eq!(p("after:2026-09"), Query::Term(Term::After(d(2026, 9, 1))));
        assert_eq!(
            p("before:2026-09"),
            Query::Term(Term::Before(d(2026, 9, 30)))
        );
        assert_eq!(p("ext:.XLSX"), Query::Term(Term::Ext("xlsx".into())));
        assert_eq!(p("kind:学院"), Query::Term(Term::Kind(SourceKind::College)));
        assert_eq!(p("has:Attachment"), Query::Term(Term::HasAttachment));
    }

    #[test]
    fn empty() {
        assert_eq!(p(""), Query::And(vec![]));
        assert_eq!(p("  "), Query::And(vec![]));
        assert_eq!(p("\u{3000}"), Query::And(vec![]));
    }

    #[test]
    fn errors() {
        assert!(matches!(err("(a"), QueryError::UnclosedParen));
        assert!(matches!(err("a)"), QueryError::UnexpectedCloseParen));
        assert!(matches!(err("()"), QueryError::EmptyGroup));
        assert!(matches!(err("a OR"), QueryError::DanglingOr));
        assert!(matches!(err("OR a"), QueryError::DanglingOr));
        assert!(matches!(err("a OR OR b"), QueryError::DanglingOr));
        assert!(matches!(err("a | )"), QueryError::DanglingOr));
        assert!(matches!(err("a -"), QueryError::DanglingMinus));
        assert!(matches!(err("\"ab"), QueryError::UnclosedQuote));
        assert!(matches!(err("\"\""), QueryError::EmptyPhrase));
        assert!(matches!(err("/ab"), QueryError::UnclosedRegex));
        assert!(matches!(err("//"), QueryError::EmptyRegex));
        assert!(matches!(err("t: a"), QueryError::MissingValue(n) if n == "t"));
        assert!(matches!(err("ext:."), QueryError::MissingValue(n) if n == "ext"));
        assert!(matches!(err("ext:/a/"), QueryError::RegexNotAllowed(_)));
        assert!(matches!(err("has:x"), QueryError::InvalidHas(_)));
        assert!(matches!(err("kind:uni"), QueryError::Kind(_)));
        assert!(matches!(err("after:abc"), QueryError::Date(_)));
    }
}
