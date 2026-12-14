//! Partial dates (`YYYY`, `YYYY-MM`, `YYYY-MM-DD`) with inclusive bounds.

use std::str::FromStr;

use chrono::NaiveDate;

#[derive(Debug, thiserror::Error)]
#[error("无效日期 {0:?}，应为 YYYY、YYYY-MM 或 YYYY-MM-DD")]
pub struct DateError(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartialDate {
    year: i32,
    month: Option<u32>,
    day: Option<u32>,
}

impl PartialDate {
    pub fn first_day(&self) -> NaiveDate {
        // Validated in `from_str`.
        NaiveDate::from_ymd_opt(self.year, self.month.unwrap_or(1), self.day.unwrap_or(1))
            .unwrap_or(NaiveDate::MIN)
    }

    pub fn last_day(&self) -> NaiveDate {
        match (self.month, self.day) {
            (Some(_), Some(_)) => self.first_day(),
            (Some(m), None) => {
                let (y, nm) = if m == 12 {
                    (self.year + 1, 1)
                } else {
                    (self.year, m + 1)
                };
                NaiveDate::from_ymd_opt(y, nm, 1)
                    .and_then(|d| d.pred_opt())
                    .unwrap_or(NaiveDate::MAX)
            }
            _ => NaiveDate::from_ymd_opt(self.year, 12, 31).unwrap_or(NaiveDate::MAX),
        }
    }
}

impl FromStr for PartialDate {
    type Err = DateError;

    fn from_str(s: &str) -> Result<Self, DateError> {
        let err = || DateError(s.to_owned());
        let num = |p: &str, max_len: usize| -> Result<u32, DateError> {
            if p.is_empty() || p.len() > max_len || !p.bytes().all(|b| b.is_ascii_digit()) {
                return Err(err());
            }
            p.parse().map_err(|_| err())
        };
        let mut parts = s.split('-');
        let y = parts.next().unwrap_or("");
        if y.len() != 4 {
            return Err(err());
        }
        let year = num(y, 4)? as i32;
        let month = parts.next().map(|p| num(p, 2)).transpose()?;
        let day = parts.next().map(|p| num(p, 2)).transpose()?;
        if parts.next().is_some() {
            return Err(err());
        }
        NaiveDate::from_ymd_opt(year, month.unwrap_or(1), day.unwrap_or(1)).ok_or_else(err)?;
        Ok(PartialDate { year, month, day })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn year_bounds() {
        let p: PartialDate = "2026".parse().unwrap();
        assert_eq!(
            (p.first_day(), p.last_day()),
            (d(2026, 1, 1), d(2026, 12, 31))
        );
    }

    #[test]
    fn month_bounds() {
        let p: PartialDate = "2024-02".parse().unwrap();
        assert_eq!(
            (p.first_day(), p.last_day()),
            (d(2024, 2, 1), d(2024, 2, 29))
        );
        let p: PartialDate = "2025-12".parse().unwrap();
        assert_eq!(p.last_day(), d(2025, 12, 31));
    }

    #[test]
    fn loose_digits() {
        let p: PartialDate = "2026-9-5".parse().unwrap();
        assert_eq!(p.first_day(), d(2026, 9, 5));
        assert_eq!(p.last_day(), d(2026, 9, 5));
    }

    #[test]
    fn rejects_invalid() {
        for s in [
            "2026-13",
            "2026-02-30",
            "26",
            "abc",
            "2026-01-01x",
            "2026-01-01-01",
            "",
        ] {
            assert!(s.parse::<PartialDate>().is_err(), "{s}");
        }
    }
}
