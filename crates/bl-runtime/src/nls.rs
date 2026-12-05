//! `nls(x, y, model, start)`: fit a model written in BioLang to data by
//! nonlinear least squares. The numerical work is `bio_core::nls`.

use bl_core::bio_core::nls::{fit, NlsOptions};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::span::Span;
use bl_core::value::{RecordMap, Value};

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn type_error(message: String, span: Span) -> BioLangError {
    BioLangError::type_error(message, Some(span))
}

/// The parameters as the model receives them: a record with the names given
/// in `start`, or a list when `start` was a list.
fn shaped(names: &Option<Vec<String>>, values: &[f64]) -> Value {
    match names {
        Some(names) => {
            let mut map = RecordMap::with_capacity(values.len());
            for (name, value) in names.iter().zip(values) {
                map.insert(name.clone(), Value::Float(*value));
            }
            Value::Record(map.into())
        }
        None => Value::List(
            values
                .iter()
                .map(|v| Value::Float(*v))
                .collect::<Vec<_>>()
                .into(),
        ),
    }
}

fn floats(values: &[f64]) -> Value {
    Value::List(
        values
            .iter()
            .map(|v| Value::Float(*v))
            .collect::<Vec<_>>()
            .into(),
    )
}

pub(crate) fn run(
    args: Vec<Value>,
    span: Span,
    call: &mut dyn FnMut(&Value, Vec<Value>) -> Result<Value>,
) -> Result<Value> {
    if args.len() < 4 || args.len() > 5 {
        return Err(BioLangError::runtime(
            ErrorKind::ArityError,
            "nls() takes 4 or 5 arguments: nls(x, y, model, start, options?)",
            Some(span),
        ));
    }
    // One value per observation, handed to the model untouched: a number, or
    // a list or record when the model has several predictors.
    let xs: Vec<Value> = match &args[0] {
        Value::List(items) => items.to_vec(),
        Value::Table(table) => table
            .rows
            .iter()
            .map(|row| {
                let mut map = RecordMap::with_capacity(row.len());
                for (column, value) in table.columns.iter().zip(row) {
                    map.insert(column.clone(), value.clone());
                }
                Value::Record(map.into())
            })
            .collect(),
        other => {
            return Err(type_error(
                format!("nls() x must be a List or a Table, got {}", other.type_of()),
                span,
            ))
        }
    };
    let ys: Vec<f64> = match &args[1] {
        Value::List(items) => items
            .iter()
            .map(|v| {
                number(v).ok_or_else(|| {
                    type_error(
                        format!("nls() y must be numbers, got {}", v.type_of()),
                        span,
                    )
                })
            })
            .collect::<Result<_>>()?,
        other => {
            return Err(type_error(
                format!("nls() y must be a List, got {}", other.type_of()),
                span,
            ))
        }
    };
    if xs.len() != ys.len() {
        return Err(type_error(
            format!("nls() x has {} values and y has {}", xs.len(), ys.len()),
            span,
        ));
    }
    let model = args[2].clone();
    if !matches!(model, Value::Function(_) | Value::NativeFunction { .. }) {
        return Err(type_error(
            format!(
                "nls() model must be a function of (x, parameters), got {}",
                model.type_of()
            ),
            span,
        ));
    }
    let bad_start = |what: &str| {
        type_error(
            format!("nls() start must be a record or list of numbers, got {what}"),
            span,
        )
    };
    let (names, start): (Option<Vec<String>>, Vec<f64>) = match &args[3] {
        Value::Record(map) => {
            let mut names = Vec::new();
            let mut values = Vec::new();
            for (name, value) in map.iter() {
                names.push(name.clone());
                values.push(
                    number(value)
                        .ok_or_else(|| bad_start(&format!("{name}: {}", value.type_of())))?,
                );
            }
            (Some(names), values)
        }
        Value::List(items) => (
            None,
            items
                .iter()
                .map(|v| number(v).ok_or_else(|| bad_start(&v.type_of().to_string())))
                .collect::<Result<_>>()?,
        ),
        other => return Err(bad_start(&other.type_of().to_string())),
    };
    let mut options = NlsOptions::default();
    if let Some(Value::Record(opts)) = args.get(4) {
        for (key, value) in opts.iter() {
            match (key.as_str(), number(value)) {
                ("max_iter", Some(n)) if n >= 1.0 => options.max_iter = n as usize,
                ("tol", Some(t)) if t > 0.0 => options.tol = t,
                _ => {
                    return Err(type_error(
                        format!("nls() does not have an option {key}: {value}. Options are max_iter and tol"),
                        span,
                    ))
                }
            }
        }
    } else if let Some(other) = args.get(4) {
        return Err(type_error(
            format!("nls() options must be a record, got {}", other.type_of()),
            span,
        ));
    }

    // The solver speaks in strings; the script's own error is kept aside so a
    // mistake in the model is reported as itself, at its own line.
    let mut model_error: Option<BioLangError> = None;
    let mut predict = |params: &[f64],
                       error: &mut Option<BioLangError>|
     -> std::result::Result<Vec<f64>, String> {
        let shaped = shaped(&names, params);
        let mut fitted = Vec::with_capacity(xs.len());
        for x in &xs {
            match call(&model, vec![x.clone(), shaped.clone()]) {
                Ok(value) => match number(&value) {
                    Some(v) => fitted.push(v),
                    None => {
                        let failure = type_error(
                            format!("nls() model must return a number, got {}", value.type_of()),
                            span,
                        );
                        let text = failure.to_string();
                        error.get_or_insert(failure);
                        return Err(text);
                    }
                },
                Err(failure) => {
                    let text = failure.to_string();
                    error.get_or_insert(failure);
                    return Err(text);
                }
            }
        }
        Ok(fitted)
    };

    let result = fit(
        |params| {
            let fitted = predict(params, &mut model_error)?;
            Ok(ys.iter().zip(&fitted).map(|(y, f)| y - f).collect())
        },
        &start,
        &options,
    );
    let fitted_model = match result {
        Ok(fit) => fit,
        Err(message) => {
            // Failing at the starting values is the model's own error.
            return Err(match model_error {
                Some(error) => error,
                None => BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("nls(): {message}"),
                    Some(span),
                ),
            });
        }
    };
    if !fitted_model.converged {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "nls(): no minimum found after {} iterations (residual sum of squares {:e} at {}). \
                 Try starting values closer to the answer, or check the model",
                fitted_model.iterations,
                fitted_model.rss,
                shaped(&names, &fitted_model.params)
            ),
            Some(span),
        ));
    }
    // A flat region passes for a minimum: nothing the solver can do lowers
    // the sum of squares, because a parameter has stopped mattering (a rate
    // so large the curve is a constant, say). That is not a fit.
    if let Some(lost) = fitted_model.std_errors.iter().position(|e| e.is_nan()) {
        let which = match &names {
            Some(names) => names[lost].clone(),
            None => format!("parameter {}", lost + 1),
        };
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "nls(): the search ended at {} where the data no longer determine {which}: a flat region, not a best fit. Try other starting values, or a model with fewer parameters",
                shaped(&names, &fitted_model.params)
            ),
            Some(span),
        ));
    }
    let fitted: Vec<f64> = ys
        .iter()
        .zip(&fitted_model.residuals)
        .map(|(y, r)| y - r)
        .collect();
    let mut out = RecordMap::with_capacity(10);
    out.insert("params".to_string(), shaped(&names, &fitted_model.params));
    out.insert(
        "std_errors".to_string(),
        shaped(&names, &fitted_model.std_errors),
    );
    out.insert("fitted".to_string(), floats(&fitted));
    out.insert("residuals".to_string(), floats(&fitted_model.residuals));
    out.insert("rss".to_string(), Value::Float(fitted_model.rss));
    out.insert("sigma".to_string(), Value::Float(fitted_model.sigma));
    out.insert("df".to_string(), Value::Int(fitted_model.df as i64));
    out.insert("n".to_string(), Value::Int(ys.len() as i64));
    out.insert(
        "iterations".to_string(),
        Value::Int(fitted_model.iterations as i64),
    );
    out.insert("converged".to_string(), Value::Bool(true));
    Ok(Value::Record(out.into()))
}
