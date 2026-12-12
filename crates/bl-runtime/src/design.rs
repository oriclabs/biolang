//! Design matrices: the columns a formula stands for, named and coded as R's
//! model.matrix does. Shared by lm, glm, the mixed models and model_matrix.

use crate::formula::{same_term, TermSet};
use crate::stats::{category_key, numeric_cell};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::matrix::Matrix;
use bl_core::value::{Arity, MeasureLevel, RecordMap, Table, Value};
use std::collections::{HashMap, HashSet};

fn bad(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::TypeError, message, None)
}

/// Put levels in order: by number for coded values,
/// alphabetically (ignoring case first) for text.
fn order_levels(levels: &mut [(String, String, Option<f64>)]) {
    if levels.iter().all(|(_, _, number)| number.is_some()) {
        levels.sort_by(|a, b| a.2.unwrap().total_cmp(&b.2.unwrap()));
    } else {
        levels.sort_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then(a.0.cmp(&b.0))
        });
    }
}

pub(crate) fn unique_levels(
    table: &Table,
    ix: usize,
    rows: &[usize],
    labelled: bool,
) -> Vec<(String, String, Option<f64>)> {
    let mut seen: Vec<(String, String, Option<f64>)> = Vec::new();
    let mut index = HashMap::new();
    for &r in rows {
        let cell = &table.rows[r][ix];
        let key = category_key(cell).expect("checked when the rows were chosen");
        if index.contains_key(&key) {
            continue;
        }
        index.insert(key.clone(), seen.len());
        let label = if labelled {
            table
                .value_label(ix, cell)
                .map(str::to_string)
                .unwrap_or_else(|| key.clone())
        } else {
            key.clone()
        };
        let number = match cell {
            Value::Str(_) | Value::Bool(_) => None,
            other => numeric_cell(other),
        };
        seen.push((key, label, number));
    }
    order_levels(&mut seen);
    seen
}

/// A predictor: its numbers, or its categories and each row's category.
pub(crate) struct Variable {
    pub(crate) name: String,
    pub(crate) levels: Option<Vec<String>>,
    /// Numbers, or the index of each row's category in `levels`.
    pub(crate) values: Vec<f64>,
}

/// The columns of a term set, named and coded as R's model.matrix codes them:
/// a category is compared with its reference when the term without it is
/// already in the model (the intercept, for a main effect), and otherwise
/// gets one column per category.
pub(crate) fn design_columns(
    set: &TermSet,
    vars: &[Variable],
    n: usize,
) -> (Vec<String>, Vec<Vec<f64>>) {
    let var = |name: &str| vars.iter().find(|v| v.name == name).expect("collected");
    let mut names = Vec::new();
    let mut columns = Vec::new();
    let mut present: Vec<Vec<String>> = Vec::new();
    if set.intercept {
        names.push("(Intercept)".to_string());
        columns.push(vec![1.0; n]);
        present.push(Vec::new());
    }
    for term in &set.terms {
        let mut built: Vec<(String, Vec<f64>)> = vec![(String::new(), vec![1.0; n])];
        let mut spans_intercept = false;
        for name in term {
            let variable = var(name);
            let parts: Vec<(String, Vec<f64>)> = match &variable.levels {
                None => vec![(name.clone(), variable.values.clone())],
                Some(levels) => {
                    let rest: Vec<String> = term.iter().filter(|t| *t != name).cloned().collect();
                    let contrasts = present.iter().any(|t| same_term(t, &rest));
                    if !contrasts && term.len() == 1 {
                        spans_intercept = true;
                    }
                    let first = usize::from(contrasts);
                    (first..levels.len())
                        .map(|level| {
                            (
                                format!("{name}{}", levels[level]),
                                variable
                                    .values
                                    .iter()
                                    .map(|&v| if v as usize == level { 1.0 } else { 0.0 })
                                    .collect(),
                            )
                        })
                        .collect()
                }
            };
            let mut next = Vec::with_capacity(built.len() * parts.len());
            for (part_name, part_values) in &parts {
                for (built_name, built_values) in &built {
                    let label = if built_name.is_empty() {
                        part_name.clone()
                    } else {
                        format!("{built_name}:{part_name}")
                    };
                    let values = built_values
                        .iter()
                        .zip(part_values)
                        .map(|(a, b)| a * b)
                        .collect();
                    next.push((label, values));
                }
            }
            built = next;
        }
        for (name, values) in built {
            names.push(name);
            columns.push(values);
        }
        present.push(term.clone());
        if spans_intercept {
            present.push(Vec::new());
        }
    }
    (names, columns)
}

/// The largest design that is built, in numbers: 400 MB of them.
const MOST_CELLS: f64 = 5e7;

/// Refuse a design too large to build, before building it. `limit` is the
/// number of coefficients there must be fewer of, where there is one.
pub(crate) fn check_size(
    set: &TermSet,
    vars: &[Variable],
    n: usize,
    limit: Option<usize>,
    func: &str,
) -> Result<()> {
    let levels: HashMap<&str, usize> = vars
        .iter()
        .map(|v| (v.name.as_str(), v.levels.as_ref().map_or(1, Vec::len)))
        .collect();
    let count = |each: &dyn Fn(usize) -> usize| -> f64 {
        set.terms
            .iter()
            .map(|term| {
                term.iter()
                    .map(|name| each(levels[name.as_str()]) as f64)
                    .product::<f64>()
            })
            .sum::<f64>()
            + f64::from(u8::from(set.intercept))
    };
    // At least this many, as each category but the reference has one.
    let least = count(&|levels| (levels - 1).max(1));
    if limit.is_some_and(|limit| least > 1000.0 && least >= limit as f64) {
        return Err(bad(format!(
            "{func}(): need more observations than predictors; the formula stands for at least {least} coefficients and there are {n} rows"
        )));
    }
    let most = count(&|levels| levels);
    if most * n as f64 > MOST_CELLS {
        return Err(bad(format!(
            "{func}(): the formula stands for up to {most} coefficients in {n} rows, which is too large a design to build; leave out interactions of many categories, or a column with a category for every row"
        )));
    }
    Ok(())
}

/// The column a formula's variable reads, and whether it was written as
/// `factor(column)`.
pub(crate) fn source(name: &str) -> (&str, bool) {
    match name
        .strip_prefix("factor(")
        .and_then(|n| n.strip_suffix(')'))
    {
        Some(column) => (column, true),
        None => (name, false),
    }
}

/// Whether a formula's variable is a category: written as factor(), held as
/// text, or declared nominal or ordinal (`set_measure`), as a coded SPSS
/// variable is.
pub(crate) fn is_category(table: &Table, name: &str) -> bool {
    let (column, factor) = source(name);
    let Some(ix) = table.col_index(column) else {
        return false;
    };
    factor
        || matches!(
            table.col_meta_at(ix).and_then(|m| m.measure),
            Some(MeasureLevel::Nominal | MeasureLevel::Ordinal)
        )
        || table
            .rows
            .iter()
            .any(|row| matches!(row[ix], Value::Str(_)) && !table.is_missing(ix, &row[ix]))
}

/// The variables of a term set, each once, in the order they come.
pub(crate) fn variable_names(set: &TermSet) -> Vec<String> {
    let mut seen = HashSet::new();
    set.terms
        .iter()
        .flatten()
        .filter(|name| seen.insert(name.as_str()))
        .cloned()
        .collect()
}

/// Read each variable from the rows `used`, which must hold a number or a
/// category there: numbers, or the categories in order with the reference
/// first. That is the first in order (by number for coded values,
/// alphabetically for text) unless `references` names another. Categories are
/// called by their value labels.
pub(crate) fn variables(
    table: &Table,
    names: &[String],
    used: &[usize],
    references: Option<&RecordMap>,
    func: &str,
) -> Result<Vec<Variable>> {
    let mut vars = Vec::new();
    for name in names {
        let ix = table.col_index(source(name).0).expect("checked");
        if !is_category(table, name) {
            vars.push(Variable {
                name: name.clone(),
                levels: None,
                values: used
                    .iter()
                    .map(|&r| numeric_cell(&table.rows[r][ix]).expect("checked"))
                    .collect(),
            });
            continue;
        }
        let mut levels = unique_levels(table, ix, used, true);
        let chosen =
            references.and_then(|r| r.get(name.as_str()).or_else(|| r.get(source(name).0)));
        if let Some(choice) = chosen {
            let wanted = category_key(choice).unwrap_or_default();
            let at =
                levels
                    .iter()
                    .position(|(key, label, _)| *key == wanted || *label == wanted)
                    .ok_or_else(|| {
                        bad(format!(
                        "{func}(): '{wanted}' is not a category of '{name}'; the categories are {}",
                        levels.iter().map(|l| l.1.as_str()).collect::<Vec<_>>().join(", ")
                    ))
                    })?;
            let reference = levels.remove(at);
            levels.insert(0, reference);
        }
        if levels.len() < 2 {
            return Err(bad(format!(
                "{func}(): '{name}' has only one category ({}) in the rows used, so there is nothing to compare it with",
                levels[0].1
            )));
        }
        let position: HashMap<&str, usize> = levels
            .iter()
            .enumerate()
            .map(|(i, (key, _, _))| (key.as_str(), i))
            .collect();
        let values = used
            .iter()
            .map(|&r| {
                let key = category_key(&table.rows[r][ix]).expect("checked");
                position[key.as_str()] as f64
            })
            .collect();
        vars.push(Variable {
            name: name.clone(),
            levels: Some(levels.into_iter().map(|(_, label, _)| label).collect()),
            values,
        });
    }
    if let Some(choices) = references {
        for (name, _) in choices.iter() {
            let named = |v: &&Variable| v.name == *name || source(&v.name).0 == name.as_str();
            match vars.iter().find(named) {
                Some(Variable { levels: Some(_), .. }) => {}
                Some(_) => {
                    return Err(bad(format!(
                        "{func}(): '{name}' is numeric, so it has no reference category; factor({name}) in the formula, or set_measure(t, \"{name}\", \"nominal\"), makes coded values categories"
                    )))
                }
                None => {
                    return Err(bad(format!(
                        "{func}(): reference names '{name}', which is not a predictor in the formula"
                    )))
                }
            }
        }
    }
    Ok(vars)
}

/// The rows where every column needed is present, and how many are not.
/// `numeric` columns must hold numbers; the first is called the outcome.
pub(crate) fn complete_rows(
    table: &Table,
    outcome: Option<&str>,
    numeric: &[&str],
    variables: &[String],
    func: &str,
) -> Result<(Vec<usize>, usize)> {
    let index = |name: &str| {
        table
            .col_index(name)
            .ok_or_else(|| bad(format!("{func}(): column '{name}' not found")))
    };
    let mut columns = Vec::new();
    for name in outcome.iter().chain(numeric) {
        columns.push((*name, index(name)?, false));
    }
    for name in variables {
        let column = source(name).0;
        columns.push((column, index(column)?, is_category(table, name)));
    }
    let mut used = Vec::new();
    let mut dropped = 0usize;
    for (r, row) in table.rows.iter().enumerate() {
        let mut complete = true;
        for (name, ix, category) in &columns {
            let cell = &row[*ix];
            if table.is_missing(*ix, cell) {
                complete = false;
                continue;
            }
            let readable = if *category {
                category_key(cell).is_some()
            } else {
                numeric_cell(cell).is_some()
            };
            if !readable {
                return Err(bad(
                    if outcome == Some(*name) && matches!(cell, Value::Str(_)) {
                        format!("{func}(): the outcome '{name}' holds text (\"{cell}\") at row {}; code it as numbers, 0 and 1 for a yes/no outcome", r + 1)
                    } else {
                        format!(
                        "{func}(): column '{name}' holds {} at row {}, which is not a number or a category",
                        cell.type_of(),
                        r + 1
                    )
                    },
                ));
            }
        }
        if complete {
            used.push(r);
        } else {
            dropped += 1;
        }
    }
    if used.is_empty() {
        return Err(bad(format!(
            "{func}(): no row has a value in every column of the model"
        )));
    }
    Ok((used, dropped))
}

/// `{column: reference category}` of the categories among `vars`.
pub(crate) fn references_record(vars: &[Variable]) -> Value {
    let mut out = RecordMap::new();
    for variable in vars {
        if let Some(levels) = &variable.levels {
            out.insert(variable.name.clone(), Value::Str(levels[0].as_str().into()));
        }
    }
    Value::Record(out.into())
}

/// A model's data, from the rows with every value in it.
pub(crate) struct ModelData {
    pub(crate) y: Vec<f64>,
    /// Whether the model has an intercept, which is not a column of `x`.
    pub(crate) intercept: bool,
    /// The other columns, row by row.
    pub(crate) x: Vec<Vec<f64>>,
    /// The names of the coefficients, `(Intercept)` first when there is one.
    pub(crate) names: Vec<String>,
    pub(crate) references: Value,
    /// Another numeric column, read from the same rows.
    pub(crate) extra: Vec<f64>,
    pub(crate) dropped: usize,
}

impl ModelData {
    pub(crate) fn names_value(&self) -> Value {
        Value::List(
            self.names
                .iter()
                .map(|name| Value::Str(name.as_str().into()))
                .collect::<Vec<_>>()
                .into(),
        )
    }
}

pub(crate) fn read(
    table: &Table,
    response: &str,
    terms: &TermSet,
    extra: Option<&str>,
    references: Option<&RecordMap>,
    func: &str,
) -> Result<ModelData> {
    let names = variable_names(terms);
    let numeric: Vec<&str> = extra.into_iter().collect();
    let (used, dropped) = complete_rows(table, Some(response), &numeric, &names, func)?;
    let vars = variables(table, &names, &used, references, func)?;
    check_size(terms, &vars, used.len(), Some(used.len()), func)?;
    let (names, columns) = design_columns(terms, &vars, used.len());
    let first = usize::from(terms.intercept);
    let cells = |name: &str| -> Vec<f64> {
        let ix = table.col_index(name).expect("checked");
        used.iter()
            .map(|&r| numeric_cell(&table.rows[r][ix]).expect("checked"))
            .collect()
    };
    Ok(ModelData {
        y: cells(response),
        intercept: terms.intercept,
        x: (0..used.len())
            .map(|i| columns[first..].iter().map(|column| column[i]).collect())
            .collect(),
        names,
        references: references_record(&vars),
        extra: extra.map(cells).unwrap_or_default(),
        dropped,
    })
}

/// Refuse a column that holds numbers and text together, unless the formula
/// says factor(): one stray word in a column of numbers would turn each of
/// them into a category.
pub(crate) fn refuse_mixed_columns(table: &Table, terms: &TermSet, func: &str) -> Result<()> {
    for name in variable_names(terms) {
        let (column, factor) = source(&name);
        let ix = table.col_index(column).expect("checked");
        if factor || !is_category(table, &name) {
            continue;
        }
        let text = |row: &Vec<Value>| matches!(row[ix], Value::Str(_));
        let Some(number) = table
            .rows
            .iter()
            .position(|row| !text(row) && !table.is_missing(ix, &row[ix]))
        else {
            continue;
        };
        if let Some(at) = table.rows.iter().position(text) {
            return Err(bad(format!(
                "{func}(): column '{column}' holds text (\"{}\") at row {}, which is not a number, and {} at row {}; recode it, or write factor({column}) to use every value as a category",
                table.rows[at][ix],
                at + 1,
                table.rows[number][ix],
                number + 1
            )));
        }
    }
    Ok(())
}

pub fn design_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![("model_matrix", Arity::Range(2, 3))]
}

pub fn is_design_builtin(name: &str) -> bool {
    name == "model_matrix"
}

pub fn call_design_builtin(_name: &str, args: Vec<Value>) -> Result<Value> {
    model_matrix(&args)
}

/// model_matrix(samples, formula, {reference?, rows?}?) -> Matrix
fn model_matrix(args: &[Value]) -> Result<Value> {
    let func = "model_matrix";
    let (Value::Table(table), formula @ (Value::Str(_) | Value::Formula(_))) = (&args[0], &args[1])
    else {
        return Err(bad(format!(
            "{func}() takes a Table with a row for each sample and a formula, as in model_matrix(samples, \"~ batch + group\"); got {} and {}",
            args[0].type_of(),
            args[1].type_of()
        )));
    };
    let options = crate::text_files::options_arg(args, 2, func, &["reference", "rows"])?;
    let references = match options.get("reference") {
        None => None,
        Some(Value::Record(choice)) => Some((**choice).clone()),
        Some(other) => {
            return Err(bad(format!(
                "{func}(): reference must be a record naming each column's reference category, such as {{group: \"control\"}}; got {}",
                other.type_of()
            )))
        }
    };
    let terms = crate::formula::read_predictors(formula, table, func)?;
    refuse_mixed_columns(table, &terms, func)?;
    let names = variable_names(&terms);
    let (used, dropped) = complete_rows(table, None, &[], &names, func)?;
    if dropped > 0 {
        // The rows stand for the columns of a count matrix, so none can go.
        return Err(bad(format!(
            "{func}(): {dropped} of {} rows have a missing value in a column of the formula; every sample needs one",
            table.rows.len()
        )));
    }
    let vars = variables(table, &names, &used, references.as_ref(), func)?;
    check_size(&terms, &vars, used.len(), None, func)?;
    let (names, columns) = design_columns(&terms, &vars, used.len());
    if names.is_empty() {
        return Err(bad(format!(
            "{func}(): the formula has no term and no intercept"
        )));
    }
    let mut matrix = Matrix::zeros(used.len(), names.len());
    for (c, column) in columns.iter().enumerate() {
        for (i, value) in column.iter().enumerate() {
            matrix.set(i, c, *value);
        }
    }
    matrix.col_names = Some(names);
    matrix.levels = Some(
        vars.iter()
            .filter_map(|v| Some((v.name.clone(), v.levels.clone()?)))
            .collect(),
    );
    if let Some(rows) = options.get("rows") {
        let name = match rows {
            Value::Str(name) if table.col_index(name).is_some() => name,
            _ => {
                return Err(bad(format!(
                    "{func}(): rows must name the column with the samples' names"
                )))
            }
        };
        let ix = table.col_index(name).expect("checked");
        matrix.row_names = Some(
            table
                .rows
                .iter()
                .map(|row| match &row[ix] {
                    Value::Str(text) => text.to_string(),
                    other => other.to_string(),
                })
                .collect(),
        );
    }
    Ok(Value::Matrix(matrix.into()))
}
