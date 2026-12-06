//! The arithmetic of an outbreak investigation: epidemiological weeks, age
//! groups, epidemic curves and attack-rate tables.
//!
//! Each is held to R (base R and lubridate) in
//! `tests/outbreak_conformance_tests.rs`.
//!
//! - `epi_week(date, system?)`: ISO 8601 weeks (Monday start, as WHO and
//!   ECDC count) or CDC MMWR weeks (Sunday start).
//! - `age_group(age, lower_bounds, labels?)`
//! - `epi_curve(table, date_col, {interval, system, group, from, to}?)`
//! - `attack_rates(table, outcome, exposures, {conf_level}?)`
//!
//! Dates are ISO text, `2025-12-20`, as the rest of BioLang keeps them.

use bl_core::bio_core::stats_ops as dist;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};

const BUILTINS: &[(&str, usize, usize)] = &[
    ("epi_week", 1, 2),
    ("age_group", 2, 3),
    ("epi_curve", 2, 3),
    ("attack_rates", 3, 4),
];

pub fn outbreak_builtin_list() -> Vec<(&'static str, Arity)> {
    BUILTINS
        .iter()
        .map(|&(name, lo, hi)| {
            (
                name,
                if lo == hi {
                    Arity::Exact(lo)
                } else {
                    Arity::Range(lo, hi)
                },
            )
        })
        .collect()
}

pub fn is_outbreak_builtin(name: &str) -> bool {
    BUILTINS.iter().any(|(n, _, _)| *n == name)
}

pub fn call_outbreak_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "epi_week" => epi_week(&args),
        "age_group" => age_group(&args),
        "epi_curve" => epi_curve(&args),
        "attack_rates" => attack_rates(&args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown outbreak builtin '{name}'"),
            None,
        )),
    }
}

fn bad(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::TypeError, message, None)
}

fn text(value: &str) -> Value {
    Value::Str(value.into())
}

// ---------------------------------------------------------------------------
// Calendar arithmetic on days since 1970-01-01 (Howard Hinnant's algorithms)
// ---------------------------------------------------------------------------

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn iso_date(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 of an ISO date (`2025-12-20`, optionally followed
/// by a time); `None` for nil.
fn parse_date(value: &Value, what: &str) -> Result<Option<i64>> {
    let s = match value {
        Value::Nil => return Ok(None),
        Value::Str(s) => s.as_str(),
        other => {
            return Err(bad(format!(
                "{what} must be a date written as text, such as \"2025-12-20\"; got {}",
                other.type_of()
            )))
        }
    };
    let refuse = || {
        bad(format!(
            "{what}: \"{s}\" is not a date written year-month-day, such as \"2025-12-20\"; date_parse(text, format) converts other layouts"
        ))
    };
    let head = s.get(..10).ok_or_else(refuse)?;
    let rest = &s[10..];
    if !(rest.is_empty() || rest.starts_with('T') || rest.starts_with(' ')) {
        return Err(refuse());
    }
    let b = head.as_bytes();
    if b[4] != b'-' || b[7] != b'-' {
        return Err(refuse());
    }
    let number = |range: std::ops::Range<usize>| head[range].parse::<u32>().map_err(|_| refuse());
    let (y, m, d) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=12).contains(&m) || d == 0 || d > month_days[m as usize - 1] {
        return Err(refuse());
    }
    Ok(Some(days_from_civil(i64::from(y), m, d)))
}

#[derive(Clone, Copy, PartialEq)]
enum WeekSystem {
    /// ISO 8601: weeks start on Monday; week 1 holds the year's first Thursday.
    Iso,
    /// CDC MMWR: weeks start on Sunday; week 1 holds the year's first Wednesday.
    Mmwr,
}

impl WeekSystem {
    fn parse(value: Option<&Value>, func: &str) -> Result<Self> {
        match value {
            None => Ok(WeekSystem::Iso),
            Some(Value::Str(s)) => match s.to_ascii_lowercase().as_str() {
                "iso" | "who" => Ok(WeekSystem::Iso),
                "mmwr" | "cdc" => Ok(WeekSystem::Mmwr),
                other => Err(bad(format!(
                    "{func}(): week system '{other}' is not known; use \"iso\" (Monday start) or \"mmwr\" (CDC, Sunday start)"
                ))),
            },
            Some(other) => Err(bad(format!(
                "{func}(): the week system must be \"iso\" or \"mmwr\", got {}",
                other.type_of()
            ))),
        }
    }

    /// The first day of the week holding `days`.
    fn start(self, days: i64) -> i64 {
        // 1970-01-01 was a Thursday: Monday-based weekday 3.
        let monday_based = (days + 3).rem_euclid(7);
        match self {
            WeekSystem::Iso => days - monday_based,
            WeekSystem::Mmwr => days - (monday_based + 1) % 7,
        }
    }

    /// (epidemiological year, week number) of `days`.
    fn week(self, days: i64) -> (i64, i64) {
        let start = self.start(days);
        // The year is that of the week's fourth day, Thursday or Wednesday.
        let (year, _, _) = civil_from_days(start + 3);
        let first = self.start(days_from_civil(year, 1, 4));
        (year, (start - first) / 7 + 1)
    }
}

// ---------------------------------------------------------------------------
// epi_week(date, system?)
// ---------------------------------------------------------------------------

fn epi_week(args: &[Value]) -> Result<Value> {
    let system = WeekSystem::parse(args.get(1), "epi_week")?;
    let Some(days) = parse_date(&args[0], "epi_week()")? else {
        return Ok(Value::Nil);
    };
    let (year, week) = system.week(days);
    let mut record = RecordMap::new();
    record.insert("year".into(), Value::Int(year));
    record.insert("week".into(), Value::Int(week));
    record.insert("start".into(), text(&iso_date(system.start(days))));
    record.insert("label".into(), text(&format!("{year}-W{week:02}")));
    Ok(Value::Record(record.into()))
}

// ---------------------------------------------------------------------------
// age_group(age, lower_bounds, labels?)
// ---------------------------------------------------------------------------

fn age_group(args: &[Value]) -> Result<Value> {
    let bounds: Vec<f64> = match &args[1] {
        Value::List(items) if !items.is_empty() => items
            .iter()
            .map(|v| match v {
                Value::Int(n) => Ok(*n as f64),
                Value::Float(f) if f.is_finite() => Ok(*f),
                other => Err(bad(format!(
                    "age_group(): lower bounds must be numbers, got {}",
                    other.type_of()
                ))),
            })
            .collect::<Result<_>>()?,
        _ => return Err(bad(
            "age_group(): give the lower bound of each group as a list, such as [0, 5, 15, 45, 65]"
                .into(),
        )),
    };
    if bounds.windows(2).any(|w| w[1] <= w[0]) {
        return Err(bad(
            "age_group(): lower bounds must increase, such as [0, 5, 15, 45, 65]".into(),
        ));
    }
    let labels: Vec<String> = match args.get(2) {
        Some(Value::List(items)) => {
            if items.len() != bounds.len() {
                return Err(bad(format!(
                    "age_group(): {} labels for {} groups; give one label per lower bound",
                    items.len(),
                    bounds.len()
                )));
            }
            items.iter().map(|v| v.to_string()).collect()
        }
        Some(other) => {
            return Err(bad(format!(
                "age_group(): labels must be a list, got {}",
                other.type_of()
            )))
        }
        None => default_labels(&bounds),
    };
    let one = |value: &Value| -> Result<Value> {
        let age = match value {
            Value::Nil => return Ok(Value::Nil),
            Value::Int(n) => *n as f64,
            Value::Float(f) if f.is_nan() => return Ok(Value::Nil),
            Value::Float(f) => *f,
            other => {
                return Err(bad(format!(
                    "age_group(): an age must be a number, got {}",
                    other.type_of()
                )))
            }
        };
        // Each group runs from its bound up to, not including, the next:
        // R's cut(right = FALSE). An age below the first bound has no group.
        Ok(match bounds.iter().rposition(|&lo| age >= lo) {
            Some(at) => text(&labels[at]),
            None => Value::Nil,
        })
    };
    match &args[0] {
        Value::List(items) => Ok(Value::List(
            items.iter().map(one).collect::<Result<Vec<_>>>()?.into(),
        )),
        value => one(value),
    }
}

/// `0-4`, `5-14`, ..., `65+` for whole-number bounds; `0-<2.5` otherwise.
fn default_labels(bounds: &[f64]) -> Vec<String> {
    let whole = bounds.iter().all(|b| b.fract() == 0.0);
    let show = |x: f64| {
        if x.fract() == 0.0 {
            format!("{}", x as i64)
        } else {
            format!("{x}")
        }
    };
    bounds
        .iter()
        .enumerate()
        .map(|(i, &lo)| match bounds.get(i + 1) {
            None => format!("{}+", show(lo)),
            Some(&next) if whole && next - 1.0 == lo => show(lo),
            Some(&next) if whole => format!("{}-{}", show(lo), show(next - 1.0)),
            Some(&next) => format!("{}-<{}", show(lo), show(next)),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// epi_curve(table, date_col, {interval, system, group, from, to}?)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Interval {
    Day,
    Week(WeekSystem),
    Month,
}

impl Interval {
    fn start(self, days: i64) -> i64 {
        match self {
            Interval::Day => days,
            Interval::Week(system) => system.start(days),
            Interval::Month => {
                let (y, m, _) = civil_from_days(days);
                days_from_civil(y, m, 1)
            }
        }
    }

    fn next(self, start: i64) -> i64 {
        match self {
            Interval::Day => start + 1,
            Interval::Week(_) => start + 7,
            Interval::Month => {
                let (y, m, _) = civil_from_days(start);
                if m == 12 {
                    days_from_civil(y + 1, 1, 1)
                } else {
                    days_from_civil(y, m + 1, 1)
                }
            }
        }
    }

    fn label(self, start: i64) -> String {
        match self {
            Interval::Day => iso_date(start),
            Interval::Week(system) => {
                let (year, week) = system.week(start);
                format!("{year}-W{week:02}")
            }
            Interval::Month => {
                let (y, m, _) = civil_from_days(start);
                format!("{y:04}-{m:02}")
            }
        }
    }
}

fn require_table<'a>(value: &'a Value, func: &str) -> Result<&'a Table> {
    match value {
        Value::Table(t) => Ok(t),
        other => Err(bad(format!(
            "{func}(): the first argument must be a Table, got {}",
            other.type_of()
        ))),
    }
}

fn column(table: &Table, name: &Value, func: &str) -> Result<(usize, String)> {
    let Value::Str(name) = name else {
        return Err(bad(format!(
            "{func}(): a column must be named as text, got {}",
            name.type_of()
        )));
    };
    let ix = table
        .col_index(name.as_str())
        .ok_or_else(|| bad(format!("{func}(): column '{name}' not found")))?;
    Ok((ix, name.as_str().to_string()))
}

fn epi_curve(args: &[Value]) -> Result<Value> {
    let table = require_table(&args[0], "epi_curve")?;
    let (date_ix, date_name) = column(table, &args[1], "epi_curve")?;
    let mut interval_name = "day".to_string();
    let mut system = WeekSystem::Iso;
    let mut group: Option<usize> = None;
    let mut bounds = (None, None);
    match args.get(2) {
        None => {}
        Some(Value::Record(options)) => {
            for (key, value) in options.iter() {
                match key.as_str() {
                    "interval" => match value {
                        Value::Str(s) => interval_name = s.to_ascii_lowercase(),
                        other => {
                            return Err(bad(format!(
                                "epi_curve(): interval must be \"day\", \"week\" or \"month\", got {}",
                                other.type_of()
                            )))
                        }
                    },
                    "system" => system = WeekSystem::parse(Some(value), "epi_curve")?,
                    "group" => group = Some(column(table, value, "epi_curve")?.0),
                    "from" => bounds.0 = parse_date(value, "epi_curve() from")?,
                    "to" => bounds.1 = parse_date(value, "epi_curve() to")?,
                    other => {
                        return Err(bad(format!(
                            "epi_curve(): unknown option '{other}'; the options are interval, system, group, from and to"
                        )))
                    }
                }
            }
        }
        Some(other) => {
            return Err(bad(format!(
                "epi_curve(): options must be a record, got {}",
                other.type_of()
            )))
        }
    }
    let interval = match interval_name.as_str() {
        "day" | "daily" => Interval::Day,
        "week" | "weekly" => Interval::Week(system),
        "month" | "monthly" => Interval::Month,
        other => {
            return Err(bad(format!(
                "epi_curve(): interval '{other}' is not known; use \"day\", \"week\" or \"month\""
            )))
        }
    };

    // The period and group of every row with a date.
    let mut cases: Vec<(i64, String)> = Vec::new();
    for row in table.rows.iter() {
        if table.is_missing(date_ix, &row[date_ix]) {
            continue;
        }
        let Some(days) = parse_date(&row[date_ix], &format!("epi_curve(): column '{date_name}'"))?
        else {
            continue;
        };
        let key = match group {
            None => String::new(),
            Some(ix) if table.is_missing(ix, &row[ix]) => "(missing)".to_string(),
            Some(ix) => table
                .value_label(ix, &row[ix])
                .map(str::to_string)
                .unwrap_or_else(|| row[ix].to_string()),
        };
        cases.push((interval.start(days), key));
    }
    if cases.is_empty() && (bounds.0.is_none() || bounds.1.is_none()) {
        return Err(bad(format!(
            "epi_curve(): no row has a date in '{date_name}'; give from and to for an empty curve"
        )));
    }
    let first = cases
        .iter()
        .map(|c| c.0)
        .chain(bounds.0.map(|d| interval.start(d)))
        .min()
        .expect("checked above");
    let last = cases
        .iter()
        .map(|c| c.0)
        .chain(bounds.1.map(|d| interval.start(d)))
        .max()
        .expect("checked above");
    if (last - first) / 7 > 10_000 && interval != Interval::Month || (last - first) > 400_000 {
        return Err(bad(format!(
            "epi_curve(): the dates run from {} to {}, which is too long a span for a curve; look for a mistyped year",
            iso_date(first),
            iso_date(last)
        )));
    }
    let mut groups: Vec<String> = cases.iter().map(|c| c.1.clone()).collect();
    groups.sort();
    groups.dedup();

    // Every period from first to last, with the ones that have no cases.
    let mut periods = Vec::new();
    let mut at = first;
    while at <= last {
        periods.push(at);
        at = interval.next(at);
    }
    let index_of = |start: i64| {
        periods
            .binary_search(&start)
            .expect("every period is listed")
    };
    let mut counts = vec![vec![0i64; groups.len()]; periods.len()];
    for (start, key) in &cases {
        let g = groups.binary_search(key).expect("every group is listed");
        counts[index_of(*start)][g] += 1;
    }
    let mut columns = vec!["start".to_string(), "label".to_string()];
    if group.is_some() {
        columns.extend(groups.iter().cloned());
        columns.push("total".to_string());
    } else {
        columns.push("count".to_string());
    }
    let rows = periods
        .iter()
        .zip(&counts)
        .map(|(&start, row_counts)| {
            let mut row = vec![text(&iso_date(start)), text(&interval.label(start))];
            if group.is_some() {
                row.extend(row_counts.iter().map(|&n| Value::Int(n)));
            }
            row.push(Value::Int(row_counts.iter().sum()));
            row
        })
        .collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

// ---------------------------------------------------------------------------
// attack_rates(table, outcome, exposures, {conf_level}?)
// ---------------------------------------------------------------------------

/// Whether a cell says yes: 1/0, true/false, or yes/no in any case.
fn yes_no(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Int(1) => Some(true),
        Value::Int(0) => Some(false),
        Value::Float(f) if *f == 1.0 => Some(true),
        Value::Float(f) if *f == 0.0 => Some(false),
        Value::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
            "yes" | "y" | "true" | "1" => Some(true),
            "no" | "n" | "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn attack_rates(args: &[Value]) -> Result<Value> {
    let table = require_table(&args[0], "attack_rates")?;
    let (outcome_ix, outcome_name) = column(table, &args[1], "attack_rates")?;
    let exposures: Vec<(usize, String)> = match &args[2] {
        Value::List(items) => items
            .iter()
            .map(|item| column(table, item, "attack_rates"))
            .collect::<Result<_>>()?,
        single @ Value::Str(_) => vec![column(table, single, "attack_rates")?],
        other => {
            return Err(bad(format!(
                "attack_rates(): exposures must be a list of column names, got {}",
                other.type_of()
            )))
        }
    };
    let mut conf_level = 0.95;
    match args.get(3) {
        None => {}
        Some(Value::Record(options)) => {
            for (key, value) in options.iter() {
                match (key.as_str(), value) {
                    ("conf_level", Value::Float(c)) if *c > 0.0 && *c < 1.0 => conf_level = *c,
                    ("conf_level", _) => return Err(bad(
                        "attack_rates(): conf_level must be a number between 0 and 1, such as 0.95"
                            .into(),
                    )),
                    (other, _) => {
                        return Err(bad(format!(
                        "attack_rates(): unknown option '{other}'; the only option is conf_level"
                    )))
                    }
                }
            }
        }
        Some(other) => {
            return Err(bad(format!(
                "attack_rates(): options must be a record, got {}",
                other.type_of()
            )))
        }
    }
    let read = |ix: usize, name: &str, row_number: usize, value: &Value| -> Result<Option<bool>> {
        if table.is_missing(ix, value) {
            return Ok(None);
        }
        yes_no(value).map(Some).ok_or_else(|| {
            bad(format!(
                "attack_rates(): column '{name}' holds \"{value}\" at row {}; code yes/no columns as yes and no, 1 and 0, or true and false",
                row_number + 1
            ))
        })
    };
    let z = dist::normal_quantile(1.0 - (1.0 - conf_level) / 2.0);
    let mut rows = Vec::with_capacity(exposures.len());
    for (ix, name) in &exposures {
        // [exposed ill, exposed well, unexposed ill, unexposed well]
        let mut cells = [0.0f64; 4];
        for (row_number, row) in table.rows.iter().enumerate() {
            let ill = read(outcome_ix, &outcome_name, row_number, &row[outcome_ix])?;
            let exposed = read(*ix, name, row_number, &row[*ix])?;
            if let (Some(ill), Some(exposed)) = (ill, exposed) {
                cells[usize::from(!exposed) * 2 + usize::from(!ill)] += 1.0;
            }
        }
        let [a, b, c, d] = cells;
        let rate = |ill: f64, total: f64| {
            if total > 0.0 {
                Value::Float(ill / total)
            } else {
                Value::Nil
            }
        };
        let (rr, lower, upper) = if a + b > 0.0 && c + d > 0.0 {
            // As risk_ratio(): Katz's log interval, with half added to every
            // cell when an ill count is zero.
            let half = if a == 0.0 || c == 0.0 { 0.5 } else { 0.0 };
            let (a2, b2, c2, d2) = (a + half, b + half, c + half, d + half);
            let rr = (a2 / (a2 + b2)) / (c2 / (c2 + d2));
            let se = (1.0 / a2 - 1.0 / (a2 + b2) + 1.0 / c2 - 1.0 / (c2 + d2)).sqrt();
            (
                Value::Float(rr),
                Value::Float((rr.ln() - z * se).exp()),
                Value::Float((rr.ln() + z * se).exp()),
            )
        } else {
            (Value::Nil, Value::Nil, Value::Nil)
        };
        let p_value = dist::fishers_exact_test(&[vec![a, b], vec![c, d]])
            .map(|f| Value::Float(f.p_value))
            .unwrap_or(Value::Nil);
        rows.push(vec![
            text(name),
            Value::Int(a as i64),
            Value::Int((a + b) as i64),
            rate(a, a + b),
            Value::Int(c as i64),
            Value::Int((c + d) as i64),
            rate(c, c + d),
            rr,
            lower,
            upper,
            p_value,
        ]);
    }
    let columns = [
        "exposure",
        "exposed_ill",
        "exposed_total",
        "attack_rate_exposed",
        "unexposed_ill",
        "unexposed_total",
        "attack_rate_unexposed",
        "risk_ratio",
        "rr_lower",
        "rr_upper",
        "p_value",
    ]
    .iter()
    .map(|c| c.to_string())
    .collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trips() {
        for days in -800_000..800_000i64 {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(iso_date(0), "1970-01-01");
        assert_eq!(iso_date(days_from_civil(2024, 2, 29)), "2024-02-29");
    }

    #[test]
    fn default_labels_name_whole_years() {
        assert_eq!(
            default_labels(&[0.0, 5.0, 15.0, 45.0, 65.0]),
            ["0-4", "5-14", "15-44", "45-64", "65+"]
        );
        assert_eq!(default_labels(&[0.0, 1.0, 2.0]), ["0", "1", "2+"]);
        assert_eq!(default_labels(&[0.0, 2.5]), ["0-<2.5", "2.5+"]);
    }
}
