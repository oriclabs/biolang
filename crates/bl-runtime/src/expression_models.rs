//! Models of gene expression, gene by gene: negative binomial for counts,
//! linear with moderated variances for log values. The numerics are in
//! `bio_core::rnaseq`; this file reads the arguments and lays out the results.

use crate::text_files::{bool_option, list, options_arg, record, str_option, type_error};
use bl_core::bio_core::parallel::Run;
use bl_core::bio_core::rnaseq::{linear, nb};
use bl_core::error::{BioLangError, Result};
use bl_core::matrix::Matrix;
use bl_core::value::{Arity, RecordMap, Table, Value};

pub fn expression_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("nb_fit", Arity::Range(2, 3)),
        ("nb_test", Arity::Range(2, 3)),
        ("nb_shrink", Arity::Range(2, 3)),
        ("vst", Arity::Range(1, 2)),
        ("tmm_factors", Arity::Range(1, 2)),
        ("gene_lm_fit", Arity::Range(2, 3)),
        ("gene_lm_test", Arity::Exact(2)),
    ]
}

pub fn is_expression_builtin(name: &str) -> bool {
    expression_builtin_list().iter().any(|(n, _)| *n == name)
}

pub fn call_expression_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "nb_fit" => nb_fit(&args),
        "nb_test" => nb_test(&args),
        "nb_shrink" => nb_shrink(&args),
        "vst" => vst(&args),
        "tmm_factors" => tmm_factors(&args),
        "gene_lm_fit" => gene_lm_fit(&args),
        "gene_lm_test" => gene_lm_test(&args),
        _ => unreachable!("claimed by is_expression_builtin"),
    }
}

// ---------------------------------------------------------------------------
// Reading arguments
// ---------------------------------------------------------------------------

/// Genes by samples, with their names.
struct Expression {
    values: nb::Counts,
    genes: Vec<String>,
    samples: Vec<String>,
    /// Whether the samples had names of their own.
    named: bool,
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

/// A Matrix, or a table with a column of gene names and one of numbers for
/// each sample. The genes are in the column `gene_col` of `opts`, or in the
/// one column of text.
fn expression(value: &Value, counts: bool, opts: &RecordMap, func: &str) -> Result<Expression> {
    let gene_col = str_option(opts, "gene_col", func)?;
    let (data, genes, samples, named) = match value {
        Value::Matrix(m) => (
            m.data.clone(),
            m.row_names
                .clone()
                .unwrap_or_else(|| (1..=m.nrow).map(|i| format!("gene{i}")).collect()),
            m.col_names
                .clone()
                .unwrap_or_else(|| (1..=m.ncol).map(|j| format!("sample{j}")).collect()),
            m.col_names.is_some(),
        ),
        Value::Table(table) => {
            let text = |c: usize| table.rows.iter().any(|row| matches!(row[c], Value::Str(_)));
            let mut names = match gene_col {
                None => None,
                Some(name) => Some(table.col_index(name).ok_or_else(|| {
                    type_error(func, format!("gene_col: there is no column '{name}'"))
                })?),
            };
            let given = names;
            let mut columns = Vec::new();
            for c in 0..table.columns.len() {
                if given == Some(c) {
                    continue;
                }
                let name = &table.columns[c];
                // 101.0 is an identifier too: other tools write a column of
                // whole numbers that way once a value in it was missing.
                let whole = || {
                    table.rows.iter().all(|row| match row[c] {
                        Value::Int(_) => true,
                        Value::Float(v) => v.fract() == 0.0,
                        _ => false,
                    })
                };
                if bl_core::bio_rows::names_identifiers(name) && !table.rows.is_empty() && whole() {
                    return Err(type_error(
                        func,
                        format!("column '{name}' looks like identifiers and not a sample's values; name the column of genes, as in {{gene_col: \"{name}\"}}, and leave out other columns that are not samples (if it is a sample, rename it)"),
                    ));
                }
                if !text(c) {
                    columns.push(c);
                } else if names.is_none() {
                    names = Some(c);
                } else {
                    return Err(type_error(func, format!("the columns '{}' and '{}' are both text; give one column of gene names and one of numbers for each sample", table.columns[names.expect("set")], table.columns[c])));
                }
            }
            let mut data = Vec::with_capacity(table.rows.len() * columns.len());
            for (r, row) in table.rows.iter().enumerate() {
                for &c in &columns {
                    data.push(number(&row[c]).ok_or_else(|| {
                        type_error(
                            func,
                            format!(
                                "column '{}' has no number at row {}",
                                table.columns[c],
                                r + 1
                            ),
                        )
                    })?);
                }
            }
            (
                data,
                match names {
                    Some(c) => table.rows.iter().map(|row| row[c].to_string()).collect(),
                    None => (1..=table.rows.len()).map(|i| format!("gene{i}")).collect(),
                },
                columns.iter().map(|&c| table.columns[c].clone()).collect(),
                true,
            )
        }
        other => {
            return Err(type_error(
                func,
                format!(
                "the first argument must be a Matrix or a Table with a row for each gene, got {}",
                other.type_of()
            ),
            ))
        }
    };
    if genes.is_empty() || samples.is_empty() {
        return Err(type_error(func, "the table has no genes or no samples"));
    }
    if let Some(i) = data
        .iter()
        .position(|v| !v.is_finite() || (counts && *v < 0.0))
    {
        return Err(type_error(
            func,
            format!(
                "gene {} in sample {} is {}; {}",
                genes[i / samples.len()],
                samples[i % samples.len()],
                data[i],
                if counts {
                    "counts are numbers of 0 or more, as they were counted and not as logarithms"
                } else {
                    "every value must be a number; leave the gene out or fill it in"
                }
            ),
        ));
    }
    Ok(Expression {
        values: nb::Counts {
            genes: genes.len(),
            samples: samples.len(),
            values: data,
        },
        genes,
        samples,
        named,
    })
}

/// The design with its rows in the order of the samples, and the names of
/// its columns.
fn design_for(value: &Value, data: &Expression, func: &str) -> Result<(nb::Design, Vec<String>)> {
    let Value::Matrix(m) = value else {
        return Err(type_error(
            func,
            format!(
                "the second argument must be a design matrix with a row for each sample, as model_matrix(samples, \"~ batch + group\") gives; got {}",
                value.type_of()
            ),
        ));
    };
    if let (Some(rows), true) = (&m.row_names, data.named) {
        for (names, whose) in [(&data.samples, "the data"), (rows, "the design")] {
            let mut seen = std::collections::HashSet::new();
            if let Some(twice) = names.iter().find(|name| !seen.insert(name.as_str())) {
                return Err(type_error(
                    func,
                    format!("the sample name '{twice}' is there more than once in {whose}, so its samples cannot be matched with their rows; give each sample a name of its own"),
                ));
            }
        }
    }
    if m.nrow != data.samples.len() {
        return Err(type_error(
            func,
            format!(
                "the design has {} rows and the data {} samples",
                m.nrow,
                data.samples.len()
            ),
        ));
    }
    let mut order: Vec<usize> = (0..m.nrow).collect();
    if let (Some(rows), true) = (&m.row_names, data.named) {
        for (slot, sample) in order.iter_mut().zip(&data.samples) {
            *slot = rows.iter().position(|row| row == sample).ok_or_else(|| {
                type_error(
                    func,
                    format!("sample '{sample}' is not among the row names of the design"),
                )
            })?;
        }
    }
    let design = nb::Design {
        samples: m.nrow,
        coefficients: m.ncol,
        x: order.iter().flat_map(|&j| m.row(j)).collect(),
    };
    let names = m
        .col_names
        .clone()
        .unwrap_or_else(|| (1..=m.ncol).map(|c| format!("x{c}")).collect());
    if !design.full_rank() {
        // Name the first column that the ones before it already give.
        let culprit = (1..=m.ncol).find(|&c| {
            !nb::Design {
                samples: m.nrow,
                coefficients: c,
                x: (0..m.nrow)
                    .flat_map(|j| design.row(j)[..c].to_vec())
                    .collect(),
            }
            .full_rank()
        });
        return Err(type_error(
            func,
            format!(
                "column '{}' of the design follows from the columns before it, so its effect cannot be told from theirs; two factors may go together in these samples, or a combination may have no sample",
                names[culprit.unwrap_or(m.ncol) - 1]
            ),
        ));
    }
    Ok((design, names))
}

fn positive(opts: &RecordMap, key: &str, func: &str) -> Result<Option<f64>> {
    match opts.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(value) => match number(value) {
            Some(v) if v >= 0.0 && v.is_finite() => Ok(Some(v)),
            _ => Err(type_error(
                func,
                format!("{key} must be a number of 0 or more, got {value}"),
            )),
        },
    }
}

/// One number for each of `n` things, every one above zero.
fn positive_list(
    opts: &RecordMap,
    key: &str,
    n: usize,
    what: &str,
    func: &str,
) -> Result<Option<Vec<f64>>> {
    match opts.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::List(items)) => {
            let values: Option<Vec<f64>> = items
                .iter()
                .map(|v| number(v).filter(|v| *v > 0.0 && v.is_finite()))
                .collect();
            match values {
                Some(values) if values.len() == n => Ok(Some(values)),
                _ => Err(type_error(
                    func,
                    format!("{key} must be a list of {n} numbers above 0, one for each {what}"),
                )),
            }
        }
        Some(other) => Err(type_error(
            func,
            format!("{key} must be a list, got {}", other.type_of()),
        )),
    }
}

/// The `dispersions` or `gene_dispersions` option. A gene without counts has
/// none, so its place may hold nil, as it does in the `genes` of a fit.
fn given_dispersions(
    opts: &RecordMap,
    key: &str,
    data: &Expression,
    func: &str,
) -> Result<Option<Vec<f64>>> {
    let Some(Value::List(items)) = opts.get(key) else {
        return positive_list(opts, key, data.genes.len(), "gene", func);
    };
    let filled = items
        .iter()
        .enumerate()
        .map(|(g, v)| match v {
            Value::Nil if g < data.genes.len() && data.values.row(g).iter().all(|k| *k == 0.0) => {
                Value::Float(1.0)
            }
            _ => v.clone(),
        })
        .collect::<Vec<_>>();
    let mut opts = opts.clone();
    opts.insert(key.into(), list(filled.into_iter()));
    positive_list(&opts, key, data.genes.len(), "gene", func)
}

fn strings(names: &[String]) -> Value {
    list(names.iter().map(|name| Value::Str(name.as_str().into())))
}

fn floats(values: &[f64]) -> Value {
    list(values.iter().map(|v| cell(*v)))
}

/// A number, or nil where there is none.
fn cell(value: f64) -> Value {
    if value.is_nan() {
        Value::Nil
    } else {
        Value::Float(value)
    }
}

fn matrix(data: Vec<f64>, rows: Vec<String>, columns: Vec<String>) -> Value {
    Value::Matrix(
        Matrix {
            nrow: rows.len(),
            ncol: columns.len(),
            data,
            row_names: Some(rows),
            col_names: Some(columns),
            levels: None,
        }
        .into(),
    )
}

fn table(columns: Vec<(&str, Vec<Value>)>) -> Value {
    let names = columns.iter().map(|(name, _)| name.to_string()).collect();
    let n = columns[0].1.len();
    let mut cells: Vec<_> = columns
        .into_iter()
        .map(|(_, values)| values.into_iter())
        .collect();
    let rows = (0..n)
        .map(|_| {
            cells
                .iter_mut()
                .map(|c| c.next().expect("as many as rows"))
                .collect()
        })
        .collect();
    Value::Table(Table::new(names, rows))
}

fn texts(values: &[String]) -> Vec<Value> {
    values
        .iter()
        .map(|v| Value::Str(v.as_str().into()))
        .collect()
}

fn cells(values: &[f64]) -> Vec<Value> {
    values.iter().map(|v| cell(*v)).collect()
}

// ---------------------------------------------------------------------------
// Contrasts
// ---------------------------------------------------------------------------

/// The categories of each factor of a design, the reference first. Empty for
/// a design that model_matrix() did not make.
type Levels = Vec<(String, Vec<String>)>;

fn levels_of(design: Option<&Value>) -> Levels {
    match design {
        Some(Value::Matrix(m)) => m.levels.clone().unwrap_or_default(),
        _ => Levels::new(),
    }
}

/// The design as a fit keeps it.
fn design_matrix(x: Vec<f64>, rows: Vec<String>, columns: Vec<String>, given: &Value) -> Value {
    match matrix(x, rows, columns) {
        Value::Matrix(mut m) => {
            std::sync::Arc::make_mut(&mut m).levels = Some(levels_of(Some(given)));
            Value::Matrix(m)
        }
        other => other,
    }
}

/// Where a comparison of categories holds when they interact with other
/// variables: ", where time is early and dose is 0". `pieces` are the names
/// of the compared factor's categories in the names of coefficients.
fn held_at(names: &[String], levels: &[(String, Vec<String>)], pieces: &[String]) -> String {
    let mut held: Vec<String> = Vec::new();
    for name in names {
        // What is left of an interaction when the factor's part is taken out.
        let Some(rest) = pieces.iter().find_map(|piece| {
            if let Some(rest) = name.strip_prefix(&format!("{piece}:")) {
                Some(rest.to_string())
            } else if let Some(rest) = name.strip_suffix(&format!(":{piece}")) {
                Some(rest.to_string())
            } else {
                name.contains(&format!(":{piece}:"))
                    .then(|| name.replacen(&format!(":{piece}:"), ":", 1))
            }
        }) else {
            continue;
        };
        let mut rest = rest.as_str();
        while !rest.is_empty() {
            let factor = levels.iter().find_map(|(name, categories)| {
                categories.iter().find_map(|category| {
                    let after = rest.strip_prefix(&format!("{name}{category}"))?;
                    (after.is_empty() || after.starts_with(':'))
                        .then(|| (format!("{name} is {}", categories[0]), after))
                })
            });
            let (text, after) = factor.unwrap_or_else(|| {
                let end = rest.find(':').unwrap_or(rest.len());
                (format!("{} is 0", &rest[..end]), &rest[end..])
            });
            if !held.contains(&text) {
                held.push(text);
            }
            rest = after.strip_prefix(':').unwrap_or(after);
        }
    }
    if held.is_empty() {
        String::new()
    } else {
        format!(", where {}", held.join(" and "))
    }
}

/// The weights of a contrast on the coefficients, and how to call it: the
/// name of a coefficient, `{factor, level, versus?}`, `{coefficient: weight}`
/// or a list of weights.
fn contrast(
    value: &Value,
    names: &[String],
    levels: &[(String, Vec<String>)],
    design: &nb::Design,
    func: &str,
) -> Result<(Vec<f64>, String)> {
    let at = |name: &str| names.iter().position(|n| n == name);
    let known = || names.join(", ");
    let unknown = |name: &str| {
        type_error(
            func,
            format!(
                "'{name}' is not a coefficient; the coefficients are {}",
                known()
            ),
        )
    };
    let mut weights = vec![0.0; names.len()];
    let label = match value {
        Value::Str(name) => {
            weights[at(name).ok_or_else(|| unknown(name))?] = 1.0;
            name.to_string()
        }
        Value::Record(map) | Value::Map(map) if map.get("factor").is_some() => {
            let options = options_arg(
                std::slice::from_ref(value),
                0,
                func,
                &["factor", "level", "versus"],
            )?;
            let factor = str_option(&options, "factor", func)?.unwrap_or_default();
            let text = |key: &str| {
                options
                    .get(key)
                    .filter(|v| !matches!(v, Value::Nil))
                    .map(|v| v.to_string())
            };
            let level = text("level")
                .ok_or_else(|| type_error(func, "a contrast with a factor needs a level"))?;
            let coded = format!("factor({factor})");
            let categories = levels
                .iter()
                .find(|(name, _)| name == factor || *name == coded)
                .map(|(_, categories)| categories.as_slice());
            let reference = categories.and_then(|c| c.first());
            let own_of = |level: &str| {
                at(&format!("{factor}{level}")).or_else(|| at(&format!("{coded}{level}")))
            };
            // The coefficient of a category. The reference, which the others
            // are compared with, has one only in a design without an
            // intercept, where the coefficients are means.
            let find = |level: &str| -> Result<Option<usize>> {
                let own = own_of(level);
                if own.is_some() || reference.is_some_and(|r| r == level) {
                    return Ok(own);
                }
                let message = match categories {
                    Some(c) if !c.iter().any(|name| name == level) => format!(
                        "'{level}' is not a category of '{factor}'; the categories are {}",
                        c.join(", ")
                    ),
                    Some(_) => format!(
                        "there is no coefficient for '{level}' of '{factor}' on its own; the coefficients are {}",
                        known()
                    ),
                    None => format!(
                        "there is no coefficient for '{level}' of '{factor}'. If it is the category the others are compared with, leave out versus, or name the other one as level and reverse the sign; the coefficients are {}",
                        known()
                    ),
                };
                Err(type_error(func, message))
            };
            let versus = text("versus");
            if versus.as_ref() == Some(&level) {
                return Err(type_error(func, "level and versus are the same"));
            }
            if versus.is_none() && reference == Some(&level) {
                return Err(type_error(
                    func,
                    format!(
                        "'{level}' is the category of '{factor}' the others are compared with; say which one to compare it with, as in versus: \"{}\"",
                        categories.and_then(|c| c.get(1)).map_or("", String::as_str)
                    ),
                ));
            }
            if let Some(i) = find(&level)? {
                weights[i] = 1.0;
            }
            let other = versus.as_ref().or(reference);
            if let Some(i) = match (&versus, other) {
                (Some(versus), _) => find(versus)?,
                (None, Some(reference)) => own_of(reference),
                (None, None) => None,
            } {
                weights[i] = -1.0;
            }
            if !design.is_change(&weights) {
                return Err(type_error(func, if versus.is_none() && reference.is_none() {
                    format!("the design has a mean for each category and does not say which is the reference, so '{level}' alone would be tested against 0; say what to compare it with, as in versus: \"...\"")
                } else {
                    format!("the design has no coefficients that compare '{level}' of '{factor}' with another category; give the weights of the coefficients, which are {}", known())
                }));
            }
            let pieces: Vec<String> = match categories {
                Some(c) => c.iter().flat_map(|c| [format!("{factor}{c}"), format!("{coded}{c}")]).collect(),
                None => vec![format!("{factor}{level}"), format!("{coded}{level}")],
            };
            format!(
                "{factor}: {level} versus {}{}",
                other.map_or("the reference", String::as_str),
                held_at(names, levels, &pieces)
            )
        }
        Value::Record(map) | Value::Map(map) => {
            let mut parts = Vec::new();
            for (name, weight) in map.iter() {
                let i = at(name).ok_or_else(|| unknown(name))?;
                weights[i] = number(weight)
                    .filter(|w| w.is_finite())
                    .ok_or_else(|| {
                        type_error(
                            func,
                            format!("the weight of '{name}' must be a number, got {weight}"),
                        )
                    })?;
            }
            for (name, weight) in names.iter().zip(&weights) {
                if *weight != 0.0 {
                    parts.push(format!("{weight} * {name}"));
                }
            }
            parts.join(" + ").replace("+ -", "- ")
        }
        Value::List(items) => {
            if items.len() != names.len() {
                return Err(type_error(
                    func,
                    format!(
                        "a list of weights needs {} numbers, one for each of {}",
                        names.len(),
                        known()
                    ),
                ));
            }
            for (slot, item) in weights.iter_mut().zip(items.iter()) {
                *slot = number(item)
                    .filter(|w| w.is_finite())
                    .ok_or_else(|| type_error(func, "the weights must be numbers"))?;
            }
            names
                .iter()
                .zip(&weights)
                .filter(|(_, w)| **w != 0.0)
                .map(|(name, w)| format!("{w} * {name}"))
                .collect::<Vec<_>>()
                .join(" + ")
                .replace("+ -", "- ")
        }
        other => {
            return Err(type_error(
                func,
                format!(
                    "a contrast is the name of a coefficient, {{factor: \"group\", level: \"treated\", versus: \"control\"}}, {{coefficient: weight}} or a list of weights; got {}",
                    other.type_of()
                ),
            ))
        }
    };
    if weights.iter().all(|w| *w == 0.0) {
        return Err(type_error(func, "every weight of the contrast is 0"));
    }
    Ok((weights, label))
}

fn weights_record(names: &[String], weights: &[f64]) -> Value {
    record(
        names
            .iter()
            .zip(weights)
            .filter(|(_, w)| **w != 0.0)
            .map(|(name, w)| (name.as_str(), Value::Float(*w)))
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Counts
// ---------------------------------------------------------------------------

const NB_METHOD: &str = "negative binomial GLM with dispersions shrunk to a trend over the mean (Love, Huber & Anders 2014)";

fn nb_fit(args: &[Value]) -> Result<Value> {
    let func = "nb_fit";
    let opts = options_arg(
        args,
        2,
        func,
        &[
            "size_factors",
            "trend",
            "dispersions",
            "gene_dispersions",
            "replace_outliers",
            "gene_col",
        ],
    )?;
    let data = expression(&args[0], true, &opts, func)?;
    let (design, names) = design_for(&args[1], &data, func)?;
    let trend = match str_option(&opts, "trend", func)? {
        None => "parametric",
        Some(name) => {
            crate::options::one_of(func, "trend", name, &["parametric", "mean"])?;
            name
        }
    };
    let replace = match opts.get("replace_outliers") {
        None | Some(Value::Nil) | Some(Value::Bool(true)) => Some(7),
        Some(Value::Bool(false)) => None,
        Some(Value::Int(n)) if *n >= 3 => Some(*n as usize),
        Some(other) => {
            return Err(type_error(func, format!("replace_outliers must be true, false or the smallest number of replicates (3 or more) to replace in, got {other}")))
        }
    };
    let dispersions = given_dispersions(&opts, "dispersions", &data, func)?;
    let gene_dispersions = given_dispersions(&opts, "gene_dispersions", &data, func)?;
    if dispersions.is_some() && gene_dispersions.is_some() {
        return Err(type_error(
            func,
            "give dispersions (used as they are) or gene_dispersions (shrunk to the trend), not both",
        ));
    }
    let options = nb::Options {
        size_factors: positive_list(&opts, "size_factors", data.samples.len(), "sample", func)?,
        mean_trend: trend == "mean",
        dispersions: dispersions.clone(),
        gene_dispersions,
        replace_from: replace,
    };
    let given = options.size_factors.is_some();
    let stop = crate::interrupt::stopper();
    let mut fit =
        nb::fit(&data.values, &design, &options, &Run::new(&stop)).map_err(|e| failed(func, e))?;
    if data.values.values.iter().any(|v| v.fract() != 0.0) {
        fit.notes
            .push("some counts are not whole numbers; they are used as they are".into());
    }
    let unsettled = fit.converged.iter().filter(|c| !**c).count();
    if unsettled > 0 {
        fit.notes.push(format!(
            "the fit did not settle for {unsettled} genes; see `converged`"
        ));
    }
    let p = names.len();
    let se: Vec<f64> = (0..data.genes.len())
        .flat_map(|g| (0..p).map(move |r| g * p * p + r * (p + 1)))
        .map(|i| fit.covariance[i].sqrt())
        .collect();
    let pairs = names
        .iter()
        .flat_map(|a| names.iter().map(move |b| format!("{a}, {b}")))
        .collect();
    let genes = table(vec![
        ("gene", texts(&data.genes)),
        ("base_mean", cells(&fit.base_mean)),
        ("dispersion", cells(&fit.dispersion)),
        ("gene_dispersion", cells(&fit.gene_dispersion)),
        ("trend_dispersion", cells(&fit.trend_dispersion)),
        (
            "dispersion_outlier",
            fit.dispersion_outlier
                .iter()
                .map(|b| Value::Bool(*b))
                .collect(),
        ),
        ("max_cooks", cells(&fit.max_cooks)),
        (
            "replaced",
            fit.replaced.iter().map(|n| Value::Int(*n as i64)).collect(),
        ),
        (
            "converged",
            fit.converged.iter().map(|b| Value::Bool(*b)).collect(),
        ),
    ]);
    Ok(record(vec![
        ("method", Value::Str(NB_METHOD.into())),
        ("genes", genes),
        (
            "coefficients",
            matrix(fit.beta, data.genes.clone(), names.clone()),
        ),
        (
            "standard_errors",
            matrix(se, data.genes.clone(), names.clone()),
        ),
        (
            "covariances",
            matrix(fit.covariance, data.genes.clone(), pairs),
        ),
        ("size_factors", floats(&fit.size_factors)),
        ("trend", trend_record(fit.trend)),
        ("prior_variance", cell(fit.prior_variance)),
        (
            "counts",
            matrix(fit.counts.values, data.genes, data.samples.clone()),
        ),
        (
            "design",
            design_matrix(design.x, data.samples, names, &args[1]),
        ),
        (
            "options",
            record(vec![
                (
                    "size_factors",
                    Value::Str(if given { "given" } else { "median of ratios" }.into()),
                ),
                (
                    "trend",
                    Value::Str(
                        if dispersions.is_some() {
                            "none: dispersions given"
                        } else {
                            trend
                        }
                        .into(),
                    ),
                ),
                (
                    "replace_outliers",
                    replace.map_or(Value::Bool(false), |n| Value::Int(n as i64)),
                ),
            ]),
        ),
        ("notes", strings(&fit.notes)),
    ]))
}

fn trend_record(trend: Option<nb::Trend>) -> Value {
    match trend {
        None => Value::Nil,
        Some(nb::Trend::Parametric { asymptotic, extra }) => record(vec![
            ("kind", Value::Str("parametric".into())),
            ("asymptotic", Value::Float(asymptotic)),
            ("extra", Value::Float(extra)),
        ]),
        Some(nb::Trend::Mean { dispersion }) => record(vec![
            ("kind", Value::Str("mean".into())),
            ("asymptotic", Value::Float(dispersion)),
            ("extra", Value::Float(0.0)),
        ]),
    }
}

/// The error of a run over the genes, which may have been stopped.
fn failed(func: &str, message: String) -> BioLangError {
    match crate::interrupt::check() {
        Err(stopped) => stopped,
        Ok(()) => type_error(func, message),
    }
}

/// A fit made by [`nb_fit`], read back from its record.
struct NbFit {
    genes: Vec<String>,
    /// The names of the samples, when they had some.
    samples: Option<Vec<String>>,
    names: Vec<String>,
    levels: Levels,
    counts: nb::Counts,
    design: nb::Design,
    base_mean: Vec<f64>,
    dispersion: Vec<f64>,
    max_cooks: Vec<f64>,
    beta: Vec<f64>,
    covariance: Vec<f64>,
    size_factors: Vec<f64>,
    trend: Option<nb::Trend>,
}

impl NbFit {
    fn read(value: &Value, func: &str) -> Result<Self> {
        let wrong = || type_error(func, "the first argument must be the record nb_fit() gives");
        let Value::Record(fit) = value else {
            return Err(wrong());
        };
        let matrix_at = |key: &str| match fit.get(key) {
            Some(Value::Matrix(m)) => Ok(m.clone()),
            _ => Err(wrong()),
        };
        let (counts, design) = (matrix_at("counts")?, matrix_at("design")?);
        let (beta, covariance) = (matrix_at("coefficients")?, matrix_at("covariances")?);
        let Some(Value::Table(genes)) = fit.get("genes") else {
            return Err(wrong());
        };
        let column = |name: &str| -> Result<Vec<f64>> {
            let ix = genes.col_index(name).ok_or_else(wrong)?;
            Ok(genes
                .rows
                .iter()
                .map(|row| number(&row[ix]).unwrap_or(f64::NAN))
                .collect())
        };
        let trend = match fit.get("trend") {
            Some(Value::Record(t)) => {
                let at = |key: &str| t.get(key).and_then(number).ok_or_else(wrong);
                Some(nb::Trend::Parametric {
                    asymptotic: at("asymptotic")?,
                    extra: at("extra")?,
                })
            }
            _ => None,
        };
        let size_factors = match fit.get("size_factors") {
            Some(Value::List(items)) => items.iter().filter_map(number).collect(),
            _ => return Err(wrong()),
        };
        let out = Self {
            genes: beta.row_names.clone().ok_or_else(wrong)?,
            samples: design.row_names.clone().and(counts.col_names.clone()),
            names: beta.col_names.clone().ok_or_else(wrong)?,
            levels: design.levels.clone().unwrap_or_default(),
            counts: nb::Counts {
                genes: counts.nrow,
                samples: counts.ncol,
                values: counts.data.clone(),
            },
            design: nb::Design {
                samples: design.nrow,
                coefficients: design.ncol,
                x: design.data.clone(),
            },
            base_mean: column("base_mean")?,
            dispersion: column("dispersion")?,
            max_cooks: column("max_cooks")?,
            beta: beta.data.clone(),
            covariance: covariance.data.clone(),
            size_factors,
            trend,
        };
        let (n, m, p) = (out.counts.genes, out.counts.samples, out.names.len());
        let whole = out.beta.len() == n * p
            && out.covariance.len() == n * p * p
            && out.base_mean.len() == n
            && out.size_factors.len() == m
            && out.design.samples == m
            && out.design.coefficients == p;
        if whole {
            Ok(out)
        } else {
            Err(wrong())
        }
    }

    fn tested(&self) -> nb::Tested<'_> {
        nb::Tested {
            counts: &self.counts,
            design: &self.design,
            base_mean: &self.base_mean,
            beta: &self.beta,
            covariance: &self.covariance,
            max_cooks: &self.max_cooks,
        }
    }
}

fn nb_test(args: &[Value]) -> Result<Value> {
    let func = "nb_test";
    let fit = NbFit::read(&args[0], func)?;
    let reduced = match &args[1] {
        Value::Record(map) | Value::Map(map) if map.get("reduced").is_some() => {
            let record = options_arg(args, 1, func, &["reduced"])?;
            let data = Expression {
                values: fit.counts.clone(),
                genes: Vec::new(),
                samples: fit.samples.clone().unwrap_or_default(),
                named: fit.samples.is_some(),
            };
            Some(design_for(&record["reduced"], &data, func)?)
        }
        _ => None,
    };
    let (weights, label) = match &reduced {
        Some((_, names)) => (
            Vec::new(),
            format!("without {}", {
                let left: Vec<&str> = fit
                    .names
                    .iter()
                    .filter(|name| !names.contains(name))
                    .map(String::as_str)
                    .collect();
                left.join(", ")
            }),
        ),
        None => contrast(&args[1], &fit.names, &fit.levels, &fit.design, func)?,
    };
    let opts = options_arg(
        args,
        2,
        func,
        &["threshold", "alternative", "alpha", "filter", "cooks"],
    )?;
    let threshold = positive(&opts, "threshold", func)?.unwrap_or(0.0);
    let alternative = match str_option(&opts, "alternative", func)? {
        None => "two_sided",
        Some(name) => {
            crate::options::one_of(
                func,
                "alternative",
                name,
                &["two_sided", "greater", "less", "within"],
            )?;
            name
        }
    };
    if alternative == "within" && threshold == 0.0 {
        return Err(type_error(
            func,
            "alternative \"within\" tests that a change is smaller than the threshold, so it needs {threshold: ...} in log2 units",
        ));
    }
    let alpha = positive(&opts, "alpha", func)?.unwrap_or(0.1);
    if alpha <= 0.0 || alpha >= 1.0 {
        return Err(type_error(func, "alpha must lie between 0 and 1"));
    }
    let filter = bool_option(&opts, "filter", func)?.unwrap_or(true);
    let cutoff = match bool_option(&opts, "cooks", func)? {
        Some(false) => None,
        _ => Some(nb::cooks_cutoff(
            fit.design.samples,
            fit.design.coefficients,
        )),
    };
    let how = nb::TestOptions {
        threshold,
        alternative: match alternative {
            "greater" => nb::Alternative::Greater,
            "less" => nb::Alternative::Less,
            "within" => nb::Alternative::Within,
            _ => nb::Alternative::Beyond,
        },
        alpha,
        filter,
        cooks_cutoff: cutoff,
    };
    if let Some((reduced, _)) = reduced {
        if threshold != 0.0 || alternative != "two_sided" {
            return Err(type_error(
                func,
                "a test against a reduced design has no direction or size, so it takes no threshold or alternative",
            ));
        }
        return likelihood_ratio(&fit, &reduced, label, &how, func);
    }
    let found = nb::test(&fit.tested(), &weights, &how);
    let significant: Vec<usize> = (0..fit.genes.len())
        .filter(|&g| found.adjusted[g] < alpha)
        .collect();
    let count =
        |status: &str| Value::Int(found.status.iter().filter(|s| **s == status).count() as i64);
    let sign = |up: bool| {
        Value::Int(
            significant
                .iter()
                .filter(|&&g| (found.change[g] > 0.0) == up)
                .count() as i64,
        )
    };
    let summary = vec![
        ("significant", Value::Int(significant.len() as i64)),
        ("up", sign(true)),
        ("down", sign(false)),
        ("no_counts", count("no counts")),
        ("outliers", count("outlier")),
        ("low_mean", count("low mean")),
    ];
    Ok(record(vec![
        (
            "method",
            Value::Str(
                format!("Wald test of a {NB_METHOD}; adjusted by Benjamini-Hochberg").into(),
            ),
        ),
        ("contrast", Value::Str(label.into())),
        ("weights", weights_record(&fit.names, &weights)),
        (
            "results",
            table(vec![
                ("gene", texts(&fit.genes)),
                ("base_mean", cells(&fit.base_mean)),
                ("log2fc", cells(&found.change)),
                ("se", cells(&found.se)),
                ("stat", cells(&found.statistic)),
                ("pvalue", cells(&found.p)),
                ("padj", cells(&found.adjusted)),
                ("status", statuses(&found)),
            ]),
        ),
        ("summary", record(summary)),
        ("filter_threshold", cell(found.filter_threshold)),
        (
            "options",
            record(vec![
                ("alpha", Value::Float(alpha)),
                ("alternative", Value::Str(alternative.into())),
                ("threshold", Value::Float(threshold)),
                ("filter", Value::Bool(filter)),
                ("cooks", cutoff.map_or(Value::Bool(false), Value::Float)),
            ]),
        ),
    ]))
}

/// The answer of `nb_test(fit, {reduced: design})`. There is no change or
/// standard error: several coefficients are tested at once.
fn likelihood_ratio(
    fit: &NbFit,
    reduced: &nb::Design,
    label: String,
    how: &nb::TestOptions,
    func: &str,
) -> Result<Value> {
    let stop = crate::interrupt::stopper();
    let found = nb::likelihood_ratio(
        &fit.tested(),
        &fit.size_factors,
        &fit.dispersion,
        reduced,
        how,
        &Run::new(&stop),
    )
    .map_err(|e| failed(func, e))?;
    let count =
        |status: &str| Value::Int(found.status.iter().filter(|s| **s == status).count() as i64);
    Ok(record(vec![
        (
            "method",
            Value::Str(
                format!("likelihood ratio test of a {NB_METHOD}; adjusted by Benjamini-Hochberg")
                    .into(),
            ),
        ),
        ("contrast", Value::Str(label.into())),
        (
            "df",
            Value::Int((fit.design.coefficients - reduced.coefficients) as i64),
        ),
        (
            "results",
            table(vec![
                ("gene", texts(&fit.genes)),
                ("base_mean", cells(&fit.base_mean)),
                ("stat", cells(&found.statistic)),
                ("pvalue", cells(&found.p)),
                ("padj", cells(&found.adjusted)),
                ("status", statuses(&found)),
            ]),
        ),
        (
            "summary",
            record(vec![
                (
                    "significant",
                    Value::Int(found.adjusted.iter().filter(|p| **p < how.alpha).count() as i64),
                ),
                ("no_counts", count("no counts")),
                ("outliers", count("outlier")),
                ("low_mean", count("low mean")),
            ]),
        ),
        ("filter_threshold", cell(found.filter_threshold)),
        (
            "options",
            record(vec![
                ("alpha", Value::Float(how.alpha)),
                ("filter", Value::Bool(how.filter)),
                (
                    "cooks",
                    how.cooks_cutoff.map_or(Value::Bool(false), Value::Float),
                ),
            ]),
        ),
    ]))
}

/// Why each gene was or was not tested.
fn statuses(found: &nb::TestResult) -> Vec<Value> {
    found
        .status
        .iter()
        .map(|s| Value::Str(if s.is_empty() { "tested" } else { s }.into()))
        .collect()
}

fn nb_shrink(args: &[Value]) -> Result<Value> {
    let func = "nb_shrink";
    let fit = NbFit::read(&args[0], func)?;
    let (weights, name) = contrast(&args[1], &fit.names, &fit.levels, &fit.design, func)?;
    let only: Vec<usize> = (0..weights.len()).filter(|&r| weights[r] != 0.0).collect();
    let coefficient = match only.as_slice() {
        [one] if weights[*one] == 1.0 => *one,
        _ => {
            return Err(type_error(
                func,
                "one coefficient is shrunk at a time; to shrink another comparison, fit a design with an intercept (\"~ group\" and not \"~ 0 + group\") and with {reference: ...} in model_matrix() so that it is a coefficient",
            ))
        }
    };
    if fit.names[coefficient] == "(Intercept)" {
        return Err(type_error(
            func,
            "the intercept is a level and not a change, so it is not shrunk",
        ));
    }
    if !fit.design.is_change(&weights) {
        return Err(type_error(
            func,
            format!("'{}' is the mean of a group and not a change, so it is not shrunk towards 0; fit a design with an intercept, \"~ group\" and not \"~ 0 + group\", where the differences are coefficients", fit.names[coefficient]),
        ));
    }
    let opts = options_arg(args, 2, func, &["prior", "scale"])?;
    let prior = match str_option(&opts, "prior", func)? {
        None => "cauchy",
        Some(name) => {
            crate::options::one_of(func, "prior", name, &["cauchy", "normal"])?;
            name
        }
    };
    let scale = positive(&opts, "scale", func)?.filter(|s| *s > 0.0);
    let kind = if prior == "normal" {
        nb::Prior::Normal
    } else {
        nb::Prior::Cauchy
    };
    let shrunk = nb::shrink(
        &fit.tested(),
        &fit.size_factors,
        &fit.dispersion,
        coefficient,
        kind,
        scale,
        &Run::new(&crate::interrupt::stopper()),
    )
    .map_err(|e| failed(func, e))?;
    let p = fit.names.len();
    let before: Vec<f64> = (0..fit.genes.len())
        .map(|g| fit.beta[g * p + coefficient])
        .collect();
    let method = match kind {
        nb::Prior::Cauchy => "posterior mode with a Cauchy prior whose scale is estimated from all genes (Zhu, Ibrahim & Love 2018)",
        nb::Prior::Normal => "posterior mode with a normal prior matched to the 95% quantile of the estimates (Love, Huber & Anders 2014)",
    };
    Ok(record(vec![
        ("method", Value::Str(method.into())),
        ("coefficient", Value::Str(name.into())),
        (
            "results",
            table(vec![
                ("gene", texts(&fit.genes)),
                ("base_mean", cells(&fit.base_mean)),
                ("log2fc", cells(&shrunk.change)),
                ("unshrunk", cells(&before)),
                ("posterior_sd", cells(&shrunk.sd)),
                ("lfsr", cells(&shrunk.false_sign)),
                ("svalue", cells(&shrunk.s_value)),
            ]),
        ),
        ("prior_scale", Value::Float(shrunk.scale)),
        (
            "options",
            record(vec![
                ("prior", Value::Str(prior.into())),
                (
                    "scale",
                    Value::Str(
                        if scale.is_some() {
                            "given"
                        } else {
                            "estimated"
                        }
                        .into(),
                    ),
                ),
            ]),
        ),
    ]))
}

fn vst(args: &[Value]) -> Result<Value> {
    let func = "vst";
    let opts = options_arg(
        args,
        1,
        func,
        &["design", "size_factors", "trend", "gene_col", "nsub"],
    )?;
    if matches!(&args[0], Value::Record(_)) {
        if opts.contains_key("nsub") {
            return Err(type_error(
                func,
                "nsub chooses the rows a new curve is fitted to; a fit already has its curve",
            ));
        }
        // The trend of a fit, which knows the design.
        let fit = NbFit::read(&args[0], func)?;
        let Some(trend) = fit.trend else {
            let given = matches!(&args[0], Value::Record(r)
                if matches!(r.get("options"), Some(Value::Record(o))
                    if matches!(o.get("trend"), Some(Value::Str(t)) if t.starts_with("none"))));
            return Err(type_error(
                func,
                if given {
                    "the fit has no dispersion trend, as its dispersions were given"
                } else {
                    "the fit has no dispersion trend, as no gene varies more than Poisson counts do; there the logarithm of normalised counts, or their square root, serves as well"
                },
            ));
        };
        let samples = match &args[0] {
            Value::Record(r) => match r.get("counts") {
                Some(Value::Matrix(m)) => m.col_names.clone().unwrap_or_default(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let data = nb::variance_stabilised(&fit.counts, &fit.size_factors, trend);
        return Ok(matrix(data, fit.genes, samples));
    }
    let data = expression(&args[0], true, &opts, func)?;
    let design = match opts.get("design") {
        None | Some(Value::Nil) => nb::Design {
            samples: data.samples.len(),
            coefficients: 1,
            x: vec![1.0; data.samples.len()],
        },
        Some(value) => design_for(value, &data, func)?.0,
    };
    let size_factors = positive_list(&opts, "size_factors", data.samples.len(), "sample", func)?;
    // A curve of its own, such as another program's: {asymptotic, extra}.
    if let Some(Value::Record(given)) = opts.get("trend") {
        let at = |key: &str| {
            match given.get(key).and_then(number) {
            Some(x) if x.is_finite() && x >= 0.0 => Ok(x),
            _ => Err(type_error(
                func,
                format!("trend needs {key}, a number of 0 or more, as in {{asymptotic: 0.01, extra: 1.5}}"),
            )),
        }
        };
        let (asymptotic, extra) = (at("asymptotic")?, at("extra")?);
        if asymptotic == 0.0 {
            return Err(type_error(
                func,
                "the trend's asymptotic dispersion must be above 0",
            ));
        }
        let size_factors = match size_factors {
            Some(s) => s,
            None => nb::size_factors(&data.values).map_err(|e| failed(func, e))?,
        };
        let trend = nb::Trend::Parametric { asymptotic, extra };
        let values = nb::variance_stabilised(&data.values, &size_factors, trend);
        return Ok(matrix(values, data.genes, data.samples));
    }
    let trend = match str_option(&opts, "trend", func)? {
        None => "parametric",
        Some(name) => {
            crate::options::one_of(func, "trend", name, &["parametric", "mean"])?;
            name
        }
    };
    // With nsub, the curve is fitted to that many rows spanning the range of
    // means, as DESeq2's vst() fits it (nsub = 1000 there); without, to every row,
    // as varianceStabilizingTransformation().
    let nsub = match opts.get("nsub") {
        None | Some(Value::Nil) => None,
        Some(Value::Int(n)) if *n >= 2 => Some(*n as usize),
        Some(_) => {
            return Err(type_error(
                func,
                "nsub must be a whole number of rows, 2 or more, such as {nsub: 1000}",
            ))
        }
    };
    let spanning;
    let (fitted, size_factors) = match nsub {
        Some(n) => {
            let s = match size_factors {
                Some(s) => s,
                None => nb::size_factors(&data.values).map_err(|e| failed(func, e))?,
            };
            let rows = nb::spanning_rows(&data.values, &s, n).map_err(|e| failed(func, e))?;
            spanning = data.values.rows(&rows);
            (&spanning, Some(s))
        }
        None => (&data.values, size_factors),
    };
    let (trend, size_factors) = nb::trend_only(
        fitted,
        &design,
        size_factors,
        trend == "mean",
        &Run::new(&crate::interrupt::stopper()),
    )
    .map_err(|e| failed(func, e))?;
    let values = nb::variance_stabilised(&data.values, &size_factors, trend);
    Ok(matrix(values, data.genes, data.samples))
}

fn tmm_factors(args: &[Value]) -> Result<Value> {
    let func = "tmm_factors";
    let opts = options_arg(
        args,
        1,
        func,
        &["reference", "trim_m", "trim_a", "gene_col"],
    )?;
    let data = expression(&args[0], true, &opts, func)?;
    let reference = match opts.get("reference") {
        None | Some(Value::Nil) => None,
        Some(value) => {
            let name = value.to_string();
            Some(
                data.samples
                    .iter()
                    .position(|s| *s == name)
                    .ok_or_else(|| {
                        type_error(
                            func,
                            format!("reference '{name}' is not one of the samples"),
                        )
                    })?,
            )
        }
    };
    let trim = |key: &str, default: f64| -> Result<f64> {
        let value = positive(&opts, key, func)?.unwrap_or(default);
        if value < 0.5 {
            Ok(value)
        } else {
            Err(type_error(
                func,
                format!("{key} is the share taken off each end, so it must be below 0.5"),
            ))
        }
    };
    let (trim_m, trim_a) = (trim("trim_m", 0.3)?, trim("trim_a", 0.05)?);
    let (factors, totals, used) =
        linear::tmm(&data.values, reference, trim_m, trim_a).map_err(|e| type_error(func, e))?;
    // What nb_fit and cpm want: library sizes times factors, about one.
    let effective: Vec<f64> = factors.iter().zip(&totals).map(|(f, t)| f * t).collect();
    let centre = (effective.iter().map(|v| v.ln()).sum::<f64>() / effective.len() as f64).exp();
    let size_factors: Vec<f64> = effective.iter().map(|v| v / centre).collect();
    Ok(record(vec![
        (
            "method",
            Value::Str("trimmed mean of M values (Robinson & Oshlack 2010)".into()),
        ),
        ("samples", strings(&data.samples)),
        ("factors", floats(&factors)),
        ("library_sizes", floats(&totals)),
        ("size_factors", floats(&size_factors)),
        ("reference", Value::Str(data.samples[used].as_str().into())),
        (
            "options",
            record(vec![
                ("trim_m", Value::Float(trim_m)),
                ("trim_a", Value::Float(trim_a)),
            ]),
        ),
    ]))
}

// ---------------------------------------------------------------------------
// Log values
// ---------------------------------------------------------------------------

const LM_METHOD: &str =
    "linear model with variances moderated towards a common value by empirical Bayes (Smyth 2004)";

fn gene_lm_fit(args: &[Value]) -> Result<Value> {
    let func = "gene_lm_fit";
    let opts = options_arg(args, 2, func, &["gene_col"])?;
    let data = expression(&args[0], false, &opts, func)?;
    let (design, names) = design_for(&args[1], &data, func)?;
    let fit = linear::fit(&data.values, &design).map_err(|e| type_error(func, e))?;
    let finite = |v: f64| {
        if v.is_finite() {
            Value::Float(v)
        } else {
            // All genes have the same variance as far as can be told.
            Value::Float(f64::INFINITY)
        }
    };
    Ok(record(vec![
        ("method", Value::Str(LM_METHOD.into())),
        (
            "genes",
            table(vec![
                ("gene", texts(&data.genes)),
                ("mean", cells(&fit.mean)),
                ("sigma", cells(&fit.sigma)),
                ("posterior_variance", cells(&fit.posterior_variance)),
            ]),
        ),
        ("coefficients", matrix(fit.beta, data.genes, names.clone())),
        (
            "unscaled_covariance",
            matrix(fit.unscaled, names.clone(), names.clone()),
        ),
        ("residual_df", Value::Float(fit.residual_df)),
        ("prior_df", finite(fit.prior_df)),
        ("prior_variance", Value::Float(fit.prior_variance)),
        (
            "design",
            design_matrix(design.x, data.samples, names, &args[1]),
        ),
    ]))
}

fn read_linear(value: &Value, func: &str) -> Result<(linear::LinearFit, Vec<String>, Vec<String>)> {
    let wrong = || {
        type_error(
            func,
            "the first argument must be the record gene_lm_fit() gives",
        )
    };
    let Value::Record(fit) = value else {
        return Err(wrong());
    };
    let (Some(Value::Matrix(beta)), Some(Value::Matrix(unscaled)), Some(Value::Table(genes))) = (
        fit.get("coefficients"),
        fit.get("unscaled_covariance"),
        fit.get("genes"),
    ) else {
        return Err(wrong());
    };
    let at = |key: &str| fit.get(key).and_then(number).ok_or_else(wrong);
    let column = |name: &str| -> Result<Vec<f64>> {
        let ix = genes.col_index(name).ok_or_else(wrong)?;
        genes
            .rows
            .iter()
            .map(|row| number(&row[ix]).ok_or_else(wrong))
            .collect()
    };
    Ok((
        linear::LinearFit {
            beta: beta.data.clone(),
            sigma: column("sigma")?,
            unscaled: unscaled.data.clone(),
            mean: column("mean")?,
            residual_df: at("residual_df")?,
            prior_df: at("prior_df")?,
            prior_variance: at("prior_variance")?,
            posterior_variance: column("posterior_variance")?,
        },
        beta.row_names.clone().ok_or_else(wrong)?,
        beta.col_names.clone().ok_or_else(wrong)?,
    ))
}

/// gene_lm_test(fit, contrast) -> t tests, or an F test when given a list of
/// contrasts.
fn gene_lm_test(args: &[Value]) -> Result<Value> {
    let func = "gene_lm_test";
    let (fit, genes, names) = read_linear(&args[0], func)?;
    let levels = match &args[0] {
        Value::Record(fit) => levels_of(fit.get("design")),
        _ => Levels::new(),
    };
    let design = match &args[0] {
        Value::Record(record) => match record.get("design") {
            Some(Value::Matrix(m)) if m.ncol == names.len() => nb::Design {
                samples: m.nrow,
                coefficients: m.ncol,
                x: m.data.clone(),
            },
            _ => {
                return Err(type_error(
                    func,
                    "the first argument must be the record gene_lm_fit() gives",
                ))
            }
        },
        _ => unreachable!("read_linear() asks for a record"),
    };
    let several = match &args[1] {
        Value::List(items) if items.iter().any(|item| number(item).is_none()) => Some(items),
        _ => None,
    };
    let adjust = |p: &[f64]| nb::benjamini_hochberg(p);
    if let Some(items) = several {
        let contrasts: Vec<(Vec<f64>, String)> = items
            .iter()
            .map(|item| contrast(item, &names, &levels, &design, func))
            .collect::<Result<_>>()?;
        let weights: Vec<Vec<f64>> = contrasts.iter().map(|(w, _)| w.clone()).collect();
        let (f, p, df1) = linear::f_test(&fit, &weights).map_err(|e| type_error(func, e))?;
        let df2 = linear::total_df(&fit);
        let labels: Vec<String> = contrasts.into_iter().map(|(_, label)| label).collect();
        return Ok(record(vec![
            (
                "method",
                Value::Str(
                    format!("moderated F test of a {LM_METHOD}; adjusted by Benjamini-Hochberg")
                        .into(),
                ),
            ),
            ("contrasts", strings(&labels)),
            (
                "results",
                table(vec![
                    ("gene", texts(&genes)),
                    ("mean", cells(&fit.mean)),
                    ("stat", cells(&f)),
                    ("pvalue", cells(&p)),
                    ("padj", cells(&adjust(&p))),
                ]),
            ),
            ("df", floats(&[df1, df2])),
            ("prior_df", Value::Float(fit.prior_df)),
            ("prior_variance", Value::Float(fit.prior_variance)),
        ]));
    }
    let (weights, label) = contrast(&args[1], &names, &levels, &design, func)?;
    let t = linear::t_test(&fit, &weights);
    Ok(record(vec![
        (
            "method",
            Value::Str(
                format!("moderated t test of a {LM_METHOD}; adjusted by Benjamini-Hochberg").into(),
            ),
        ),
        ("contrast", Value::Str(label.into())),
        ("weights", weights_record(&names, &weights)),
        (
            "results",
            table(vec![
                ("gene", texts(&genes)),
                ("mean", cells(&fit.mean)),
                ("log2fc", cells(&t.change)),
                ("se", cells(&t.se)),
                ("stat", cells(&t.t)),
                ("pvalue", cells(&t.p)),
                ("padj", cells(&adjust(&t.p))),
            ]),
        ),
        ("df", Value::Float(t.df)),
        ("prior_df", Value::Float(fit.prior_df)),
        ("prior_variance", Value::Float(fit.prior_variance)),
    ]))
}
