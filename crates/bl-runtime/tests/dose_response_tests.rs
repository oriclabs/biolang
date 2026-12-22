//! Dose-response fitting against R's drc (drm with LL.4 / LL.5), and
//! absolute-response back-calculation against car::deltaMethod.

use bl_core::value::{RecordMap, Table, Value};
use bl_runtime::dose_response::call_dose_response_builtin;

fn floats(values: &[f64]) -> Value {
    Value::List(
        values
            .iter()
            .map(|v| Value::Float(*v))
            .collect::<Vec<_>>()
            .into(),
    )
}

fn options(pairs: &[(&str, Value)]) -> Value {
    let mut map = RecordMap::new();
    for (k, v) in pairs {
        map.insert((*k).into(), v.clone());
    }
    Value::Record(map.into())
}

fn num(record: &Value, key: &str) -> f64 {
    match record {
        Value::Record(map) => match map.get(key) {
            Some(Value::Float(f)) => *f,
            Some(Value::Int(i)) => *i as f64,
            other => panic!("{key}: {other:?}"),
        },
        other => panic!("expected Record, got {other:?}"),
    }
}

fn table(value: &Value) -> &Table {
    match value {
        Value::Table(t) => t,
        other => panic!("expected Table, got {other:?}"),
    }
}

fn cell(t: &Table, row: usize, column: &str) -> f64 {
    match &t.rows[row][t.col_index(column).unwrap()] {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        other => panic!("{column}: {other:?}"),
    }
}

/// An estimate within `fraction` of R's standard error of R's estimate:
/// drc stops at optim's relative tolerance, so its estimates sit a little off
/// the least-squares minimum that bl reaches, by far less than their
/// uncertainty.
fn near(actual: f64, expected: f64, se: f64, fraction: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= fraction * se,
        "{what}: got {actual}, R gives {expected} (SE {se})"
    );
}

fn close(actual: f64, expected: f64, relative: f64, what: &str) {
    let scale = expected.abs().max(1e-12);
    assert!(
        ((actual - expected) / scale).abs() < relative,
        "{what}: got {actual}, R gives {expected}"
    );
}

/// A decreasing viability curve, three replicates, two values missing.
fn viability() -> (Value, Value) {
    let dose = [0.001, 0.01, 0.1, 1.0, 10.0, 100.0];
    let reps = [
        [
            Some(99.1),
            Some(97.0),
            Some(84.2),
            Some(51.3),
            Some(14.8),
            Some(4.1),
        ],
        [
            Some(98.4),
            None,
            Some(86.0),
            Some(48.9),
            Some(16.2),
            Some(3.5),
        ],
        [
            Some(100.2),
            Some(95.8),
            Some(82.7),
            None,
            Some(13.9),
            Some(5.0),
        ],
    ];
    let mut x = Vec::new();
    let mut y = Vec::new();
    for rep in reps {
        for (d, r) in dose.iter().zip(rep) {
            x.push(Value::Float(*d));
            y.push(r.map(Value::Float).unwrap_or(Value::Nil));
        }
    }
    (Value::List(x.into()), Value::List(y.into()))
}

/// An increasing ELISA standard curve with a zero standard.
fn elisa() -> (Value, Value) {
    let conc = [0.0, 15.6, 31.2, 62.5, 125.0, 250.0, 500.0, 1000.0];
    let od = [
        0.051, 0.049, 0.092, 0.088, 0.141, 0.137, 0.245, 0.251, 0.452, 0.441, 0.810, 0.828, 1.351,
        1.322, 1.912, 1.948,
    ];
    let x: Vec<f64> = conc.iter().flat_map(|c| [*c, *c]).collect();
    (floats(&x), floats(&od))
}

fn fit(x: Value, y: Value, opts: Option<Value>) -> Value {
    let mut args = vec![x, y];
    args.extend(opts);
    call_dose_response_builtin("fit_dose_response", args).unwrap()
}

fn coefficient(fit: &Value, term: &str, column: &str) -> f64 {
    let Value::Record(map) = fit else { panic!() };
    let t = table(map.get("coefficients").unwrap());
    let row = t
        .rows
        .iter()
        .position(|r| r[0] == Value::Str(term.into()))
        .unwrap_or_else(|| panic!("no term {term}"));
    cell(t, row, column)
}

// drm(resp ~ dose, fct = LL.4()): coefficients, standard errors, residual
// standard error, and ED(fit, c(50, 90), interval = "delta"). Estimates are
// compared in units of their standard error (see `near`), and bl's RSS is
// never above drc's.
#[test]
fn ll4_matches_drc() {
    let (x, y) = viability();
    let f = fit(x, y, None);
    for (term, estimate, se) in [
        ("b", 0.759075340360, 0.0259350191770),
        ("c", 1.149903896596, 0.9146528795209),
        ("d", 99.538976578650, 0.6300773447581),
        ("e", 0.961566996583, 0.0492567862227),
    ] {
        near(coefficient(&f, term, "estimate"), estimate, se, 1e-3, term);
        close(coefficient(&f, term, "std_error"), se, 1e-4, term);
    }
    close(num(&f, "rse"), 1.1585872894, 1e-5, "rse");
    assert_eq!(num(&f, "df"), 12.0);
    close(num(&f, "rss"), 16.1078940858, 1e-8, "rss");
    assert!(num(&f, "rss") <= 16.107894085844 + 1e-12);
    close(
        coefficient(&f, "e", "p_value"),
        1.85016824689e-10,
        1e-3,
        "p",
    );

    let ed = call_dose_response_builtin("effective_dose", vec![f.clone(), floats(&[50.0, 90.0])])
        .unwrap();
    let ed = table(&ed);
    near(
        cell(ed, 0, "estimate"),
        0.961566996583,
        0.0492567862227,
        1e-3,
        "ED50",
    );
    near(
        cell(ed, 1, "estimate"),
        17.381660876293,
        2.1023975173979,
        1e-3,
        "ED90",
    );
    close(cell(ed, 1, "std_error"), 2.1023975173979, 1e-4, "ED90 se");
    near(
        cell(ed, 1, "lower"),
        12.800930192326,
        2.1023975173979,
        1e-3,
        "ED90 lower",
    );
    near(
        cell(ed, 1, "upper"),
        21.96239156026,
        2.1023975173979,
        1e-3,
        "ED90 upper",
    );

    // predict(fit, newdata, interval = "confidence")
    let p =
        call_dose_response_builtin("predict_dose_response", vec![f, floats(&[0.05, 2.0])]).unwrap();
    let p = table(&p);
    // R's interval half-widths give the standard errors: 1.0750517849 / t(12)
    // and 1.5170170758 / t(12).
    near(
        cell(p, 0, "prediction"),
        90.1086119540,
        0.4934,
        1e-3,
        "pred",
    );
    near(
        cell(p, 0, "lower"),
        89.0335601692,
        0.4934,
        1e-3,
        "pred lower",
    );
    near(
        cell(p, 1, "upper"),
        38.5294110841,
        0.6963,
        1e-3,
        "pred upper",
    );
}

// LL.5 (asymmetric) and LL.4 with the lower asymptote fixed at 0.
#[test]
fn ll5_and_fixed_parameters_match_drc() {
    let (x, y) = viability();
    let f5 = fit(
        x.clone(),
        y.clone(),
        Some(options(&[("model", Value::Str("LL.5".into()))])),
    );
    for (term, estimate, se) in [
        ("b", 0.701299530899, 0.0559323920341),
        ("c", 2.426676769890, 1.3181710194493),
        ("d", 99.935129744952, 0.7506442077208),
        ("e", 1.742378335840, 1.0723733359489),
        ("f", 1.383172433870, 0.4439418980311),
    ] {
        near(coefficient(&f5, term, "estimate"), estimate, se, 1e-2, term);
        close(coefficient(&f5, term, "std_error"), se, 1e-2, term);
    }
    close(num(&f5, "rss"), 14.5360661466, 1e-5, "rss");
    assert!(num(&f5, "rss") <= 14.5360661466);
    let ed = call_dose_response_builtin("effective_dose", vec![f5, floats(&[50.0])]).unwrap();
    near(
        cell(table(&ed), 0, "estimate"),
        0.943900553779,
        0.0484951330674,
        1e-2,
        "LL.5 ED50",
    );
    close(
        cell(table(&ed), 0, "std_error"),
        0.0484951330674,
        1e-2,
        "LL.5 ED50 se",
    );

    let fixed = options(&[("fixed", options(&[("c", Value::Float(0.0))]))]);
    let f3 = fit(x, y, Some(fixed));
    near(
        coefficient(&f3, "b", "estimate"),
        0.736325236009,
        0.0177302562894,
        1e-3,
        "b",
    );
    assert!(num(&f3, "rss") <= 18.1351197954);
    close(
        coefficient(&f3, "e", "std_error"),
        0.0423500715120,
        1e-4,
        "e se",
    );
    assert_eq!(num(&f3, "df"), 13.0);
    assert_eq!(num(&f3, "c"), 0.0);
    let Value::Record(map) = &f3 else { panic!() };
    assert_eq!(table(map.get("coefficients").unwrap()).rows.len(), 3);
}

// An increasing ELISA standard curve (b < 0) with a zero standard; unknown
// ODs back-calculated to concentrations. The estimate matches drc's
// ED(type = "absolute"); the standard error is the delta method over all four
// parameters, as car::deltaMethod gives it.
#[test]
fn elisa_back_calculation() {
    let (x, y) = elisa();
    let f = fit(x, y, None);
    near(
        coefficient(&f, "b", "estimate"),
        -1.1384040503197,
        0.02951948002460,
        1e-3,
        "b",
    );
    near(
        coefficient(&f, "e", "estimate"),
        649.0255145706584,
        39.55019816594390,
        1e-3,
        "e",
    );
    assert!(num(&f, "rss") <= 0.00149849863818);
    // drc's own figure is 39.5502, from optim's coarse Hessian at its loosely
    // converged estimates; at the minimum, with a fine Hessian, R gives this.
    close(
        coefficient(&f, "e", "std_error"),
        39.55891387578,
        1e-4,
        "e se",
    );
    // Relative EDs on an increasing curve count from the control (low) end.
    let ed =
        call_dose_response_builtin("effective_dose", vec![f.clone(), floats(&[90.0])]).unwrap();
    near(
        cell(table(&ed), 0, "estimate"),
        4471.879429900,
        486.7073793928,
        1e-3,
        "ED90",
    );

    let back =
        call_dose_response_builtin("back_calculate", vec![f.clone(), floats(&[0.3, 1.0])]).unwrap();
    let back = table(&back);
    near(
        cell(back, 0, "concentration"),
        78.7566197895,
        1.43280891308,
        1e-3,
        "0.3",
    );
    close(cell(back, 0, "std_error"), 1.43280891308, 1e-4, "0.3 se");
    near(
        cell(back, 1, "concentration"),
        326.7643716944,
        2.558897720,
        1e-3,
        "1.0",
    );
    close(cell(back, 1, "std_error"), 2.558897720, 1e-4, "1.0 se");

    // Outside the curve's range: no concentration.
    let out = call_dose_response_builtin("back_calculate", vec![f, floats(&[5.0])]).unwrap();
    assert_eq!(table(&out).rows[0][1], Value::Nil);
}

#[test]
fn bad_input_is_explained() {
    let err = |args: Vec<Value>| {
        call_dose_response_builtin("fit_dose_response", args)
            .unwrap_err()
            .into_info()
            .message
    };
    assert!(err(vec![floats(&[1.0, 2.0]), floats(&[1.0])]).contains("same length"));
    assert!(err(vec![floats(&[1.0, 2.0, 3.0]), floats(&[1.0, 2.0, 3.0])]).contains("at least"));
    assert!(err(vec![
        floats(&[1.0, 2.0, 3.0, 4.0, 5.0]),
        floats(&[1.0, 2.0, 3.0, 4.0, 5.0]),
        options(&[("model", Value::Str("W1.4".into()))])
    ])
    .contains("LL.4"));
}
