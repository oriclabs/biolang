//! `nls(x, y, model, start)`: fit a model written in BioLang to data by
//! nonlinear least squares. The numerical work is `bio_core::nls`.

use bl_core::bio_core::nls::{fit, FitError, NlsOptions, Stop};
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

/// Whether a failure of the model means "no value at these parameters", which
/// the solver answers by trying a shorter step.
///
/// Only arithmetic that has no answer qualifies. Everything else is a reason
/// to stop: an interrupt or a refused permission must not be swallowed, and a
/// misspelt name or a wrong type is a mistake in the model that no other
/// parameter value will cure. Treating those as undefined territory let a fit
/// carry on, and finish as "converged", on a run the user had cancelled.
fn is_undefined_here(error: &BioLangError) -> bool {
    matches!(error.kind, ErrorKind::DivisionByZero)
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
    if let Some(at) = ys.iter().position(|y| !y.is_finite()) {
        return Err(type_error(
            format!("nls() y must be finite numbers, and y[{at}] is {}", ys[at]),
            span,
        ));
    }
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
    // What rounding alone can do to a residual: the model predicts values the
    // size of y, so a change smaller than this says nothing about a slope.
    options.noise = f64::EPSILON * ys.iter().fold(0.0f64, |m, y| m.max(y.abs()));
    if let Some(Value::Record(opts)) = args.get(4) {
        for (key, value) in opts.iter() {
            match (key.as_str(), number(value)) {
                // A whole number, and small enough to mean what it says as a
                // count: 1.5 used to run one iteration and 1e30 "forever".
                ("max_iter", Some(n))
                    if n.fract() == 0.0 && (1.0..=f64::from(u32::MAX)).contains(&n) =>
                {
                    options.max_iter = n as usize
                }
                ("tol", Some(t)) if t.is_finite() && t > 0.0 => options.tol = t,
                ("max_iter", _) => {
                    return Err(type_error(
                        format!(
                            "nls() max_iter must be a whole number from 1 to {}, got {value}",
                            u32::MAX
                        ),
                        span,
                    ))
                }
                ("tol", _) => {
                    return Err(type_error(
                        format!("nls() tol must be a positive, finite number, got {value}"),
                        span,
                    ))
                }
                _ => {
                    return Err(type_error(
                        format!("nls() has no option {key}. Options are max_iter and tol"),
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

    // The solver speaks in strings; the script's own error is kept beside it
    // so that a failure is reported as itself, at its own line. Only the most
    // recent one is kept: an earlier one belongs to a trial step the solver
    // recovered from, and is not why the fit ended.
    let mut last_error: Option<BioLangError> = None;
    let mut predict =
        |params: &[f64], last: &mut Option<BioLangError>| -> std::result::Result<Vec<f64>, Stop> {
            let shaped = shaped(&names, params);
            let mut fitted = Vec::with_capacity(xs.len());
            for x in &xs {
                let failure = match call(&model, vec![x.clone(), shaped.clone()]) {
                    Ok(value) => match number(&value) {
                        Some(v) => {
                            fitted.push(v);
                            continue;
                        }
                        None => type_error(
                            format!("nls() model must return a number, got {}", value.type_of()),
                            span,
                        ),
                    },
                    Err(failure) => failure,
                };
                let text = failure.to_string();
                let stop = if is_undefined_here(&failure) {
                    Stop::Undefined(text)
                } else {
                    Stop::Abort(text)
                };
                *last = Some(failure);
                return Err(stop);
            }
            Ok(fitted)
        };

    let result = fit(
        |params| {
            let fitted = predict(params, &mut last_error)?;
            Ok(ys.iter().zip(&fitted).map(|(y, f)| y - f).collect())
        },
        &start,
        &options,
    );
    let fitted_model = match result {
        Ok(fit) => fit,
        // The model failed at the starting values or asked to stop: its own
        // error, with its own kind, so an interrupt stays an interrupt.
        Err(FitError::Model(message)) => {
            return Err(last_error.unwrap_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("nls(): {message}"),
                    Some(span),
                )
            }))
        }
        Err(FitError::Problem(message)) => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("nls(): {message}"),
                Some(span),
            ))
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

#[cfg(test)]
mod tests {
    use super::*;
    use bl_core::value::Arity;

    /// `nls()` on y = sqrt(a) * x from a = 50, with `model` standing in for
    /// the script's function. The answer is a = 2.
    fn fit_with(mut model: impl FnMut(f64, f64, usize) -> Result<Value>) -> (Result<Value>, usize) {
        let xs: Vec<f64> = (1..=6).map(f64::from).collect();
        let ys: Vec<f64> = xs.iter().map(|x| 2.0f64.sqrt() * x).collect();
        let mut start = RecordMap::new();
        start.insert("a".to_string(), Value::Float(50.0));
        let args = vec![
            floats(&xs),
            floats(&ys),
            Value::NativeFunction {
                name: "model".into(),
                arity: Arity::Exact(2),
            },
            Value::Record(start.into()),
        ];
        let mut calls = 0;
        let result = run(args, Span::new(0, 0), &mut |_, arguments| {
            calls += 1;
            let x = number(&arguments[0]).unwrap();
            let Value::Record(params) = &arguments[1] else {
                unreachable!()
            };
            model(x, number(params.get("a").unwrap()).unwrap(), calls)
        });
        (result, calls)
    }

    fn failure(kind: ErrorKind) -> BioLangError {
        BioLangError::runtime(kind, "stop", None)
    }

    fn curve(x: f64, a: f64) -> Result<Value> {
        // Dividing by zero stands for any point where the model has no value.
        if a < 0.0 {
            return Err(failure(ErrorKind::DivisionByZero));
        }
        Ok(Value::Float(a.sqrt() * x))
    }

    #[test]
    fn a_point_where_the_model_has_no_value_is_stepped_around() {
        let (result, _) = fit_with(|x, a, _| curve(x, a));
        let Value::Record(fit) = result.unwrap() else {
            unreachable!()
        };
        let Some(Value::Record(params)) = fit.get("params") else {
            unreachable!()
        };
        assert!((number(params.get("a").unwrap()).unwrap() - 2.0).abs() < 1e-8);
    }

    #[test]
    fn an_interrupt_or_a_real_mistake_ends_the_fit_and_is_reported_as_itself() {
        for kind in [
            ErrorKind::Interrupted,
            ErrorKind::PermissionDenied,
            ErrorKind::RecursionLimit,
            ErrorKind::NameError,
            ErrorKind::TypeError,
            ErrorKind::ArityError,
            ErrorKind::IOError,
        ] {
            // Late enough that undefined points have already been met and
            // recovered from: their error must not be the one reported.
            let stop_at = 40;
            let (result, calls) = fit_with(|x, a, call| {
                if call == stop_at {
                    return Err(failure(kind.clone()));
                }
                curve(x, a)
            });
            let error = result
                .err()
                .unwrap_or_else(|| panic!("{kind:?} was swallowed and the fit reported"));
            assert_eq!(error.kind, kind);
            assert_eq!(
                calls, stop_at,
                "{kind:?}: the model was called again after it failed"
            );
        }
    }
}
