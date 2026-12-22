//! An options argument that is not a record is an error, not ignored.

use bl_core::value::{RecordMap, Value};
use bl_runtime::builtins::call_builtin;
use bl_runtime::options::OPTIONS_AT;

fn call(name: &str, at: usize, options: Value) -> Result<Value, String> {
    let mut args = vec![Value::Nil; at];
    args.push(options);
    call_builtin(name, args).map_err(|e| e.into_info().message)
}

#[test]
fn options_that_are_not_a_record_are_refused() {
    let mut checked = 0;
    for (at, example, names) in OPTIONS_AT {
        for name in *names {
            for wrong in [
                Value::Str("nonsense".into()),
                Value::Int(7),
                Value::Bool(true),
                Value::List(vec![].into()),
            ] {
                let said = call(name, *at, wrong).expect_err(name);
                assert!(
                    said.starts_with(&format!(
                        "{name}(): options must be a Record such as {{{example}}}, got "
                    )),
                    "{name}: {said}"
                );
            }
            // Nil and a record pass this check; the missing data is refused.
            for right in [Value::Nil, Value::Record(RecordMap::new().into())] {
                if let Err(said) = call(name, *at, right) {
                    assert!(!said.contains("options must be a Record"), "{name}: {said}");
                }
            }
            checked += 1;
        }
    }
    assert!(checked > 100, "{checked}");
}

/// The place given for each builtin is one it has, and its last.
#[test]
fn the_place_is_the_last_argument() {
    use bl_core::value::Arity;
    let arities: std::collections::HashMap<_, _> = bl_runtime::builtins::all_builtin_arities()
        .into_iter()
        .collect();
    for (at, _, names) in OPTIONS_AT {
        for name in *names {
            let arity = arities.get(*name);
            let arity = arity.unwrap_or_else(|| panic!("{name} is not a builtin"));
            assert!(
                matches!(arity, Arity::Range(_, most) if *most == at + 1),
                "{name}: {arity:?}"
            );
        }
    }
}

#[test]
fn the_error_says_what_to_write() {
    let sequences = Value::List(vec![Value::Str("ACGT".into()), Value::Str("ACGA".into())].into());
    let said = call_builtin("distance_matrix", vec![sequences, Value::Str("k80".into())])
        .unwrap_err()
        .into_info()
        .message;
    assert_eq!(
        said,
        "distance_matrix(): options must be a Record such as {model: \"k80\"}, got Str"
    );
}

/// kaplan_meier takes events there for a list of times, options for a table.
#[test]
fn kaplan_meier_of_a_table_takes_options_second() {
    let table = bl_core::value::Table::new(
        vec!["time".into(), "event".into()],
        vec![vec![Value::Float(1.0), Value::Int(1)]],
    );
    let args = vec![Value::Table(table), Value::Str("group".into())];
    let said = call_builtin("kaplan_meier", args)
        .unwrap_err()
        .into_info()
        .message;
    assert!(said.contains("options must be a Record, got Str"), "{said}");
    let numbers = |v: f64| Value::List(vec![Value::Float(v), Value::Float(v)].into());
    let events = Value::List(vec![Value::Int(1), Value::Int(1)].into());
    call_builtin("kaplan_meier", vec![numbers(1.0), events]).unwrap();
}
