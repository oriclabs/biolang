//! Sorting values. Rust's own sort may panic when a comparison has no
//! consistent order, as one that a script wrote may not.

use crate::error::{BioLangError, ErrorKind, Result};
use crate::value::Value;
use bio_core::number_order::NumberOrder;
use std::cmp::Ordering;

/// A place for every value: nil, then false and true, numbers with NaN last,
/// texts, and lists by their first different item. Values of other types stay
/// as they were, behind these.
pub fn value_order(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => a.cmp(b),
        (Value::Float(a), Value::Float(b)) => a.order(b),
        (Value::Int(a), Value::Float(b)) => whole_and_decimal(*a, *b),
        (Value::Float(a), Value::Int(b)) => whole_and_decimal(*b, *a).reverse(),
        (Value::Str(a), Value::Str(b)) => a.cmp(b),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::List(a), Value::List(b)) => a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| value_order(x, y))
            .find(|order| *order != Ordering::Equal)
            .unwrap_or_else(|| a.len().cmp(&b.len())),
        _ => kind(a).cmp(&kind(b)),
    }
}

/// `value_order` from the last to the first, with NaN and nil last still.
pub fn value_order_down(a: &Value, b: &Value) -> Ordering {
    let nan = |v: &Value| matches!(v, Value::Float(f) if f.is_nan());
    match (nan(a), nan(b)) {
        (true, false) if !matches!(b, Value::Nil) => Ordering::Greater,
        (false, true) if !matches!(a, Value::Nil) => Ordering::Less,
        _ => value_order(b, a),
    }
}

/// Not through a Float, which cannot tell 2^53 from 2^53 + 1.
fn whole_and_decimal(a: i64, b: f64) -> Ordering {
    if b.is_nan() {
        return Ordering::Less;
    }
    let below = b.floor();
    (a as i128).cmp(&(below as i128)).then(if b > below {
        Ordering::Less
    } else {
        Ordering::Equal
    })
}

fn kind(value: &Value) -> u8 {
    match value {
        Value::Nil => 0,
        Value::Bool(_) => 1,
        Value::Int(_) | Value::Float(_) => 2,
        Value::Str(_) => 3,
        Value::List(_) => 4,
        _ => 5,
    }
}

/// Sorts numbers, texts or true and false, as `sort(list)` does. Values that
/// cannot be told apart by size are an error.
pub fn sort_alike(items: &mut [Value]) -> Result<()> {
    let sortable = |v: &Value| (1..=3).contains(&kind(v));
    if let Some(first) = items.first() {
        if let Some(other) = items
            .iter()
            .find(|v| items.len() > 1 && (!sortable(v) || kind(v) != kind(first)))
        {
            let message = match sortable(other) {
                true => format!(
                    "cannot compare values for sorting: {} and {}",
                    first.type_of(),
                    other.type_of()
                ),
                false => format!("cannot compare values for sorting: {}", other.type_of()),
            };
            return Err(BioLangError::runtime(ErrorKind::TypeError, message, None));
        }
    }
    items.sort_by(value_order);
    Ok(())
}

/// Sorts with a comparison that may fail, and that may contradict itself:
/// equal items keep their order, and every item is in the result whatever the
/// comparison says.
pub fn sort_with<T>(
    items: Vec<T>,
    mut compare: impl FnMut(&T, &T) -> Result<Ordering>,
) -> Result<Vec<T>> {
    let n = items.len();
    let mut order: Vec<usize> = (0..n).collect();
    let mut next = order.clone();
    let mut width = 1;
    while width < n {
        for start in (0..n).step_by(2 * width) {
            let (middle, end) = ((start + width).min(n), (start + 2 * width).min(n));
            let (mut left, mut right) = (start, middle);
            for place in next[start..end].iter_mut() {
                let from_right = left == middle
                    || (right < end
                        && compare(&items[order[right]], &items[order[left]])? == Ordering::Less);
                let from = if from_right { &mut right } else { &mut left };
                *place = order[*from];
                *from += 1;
            }
        }
        std::mem::swap(&mut order, &mut next);
        width *= 2;
    }
    let mut items: Vec<Option<T>> = items.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|i| items[i].take()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_values_have_one_order() {
        let values: Vec<Value> = (0..400)
            .map(|i| match i % 8 {
                0 => Value::Nil,
                1 => Value::Float(f64::NAN),
                2 => Value::Int(i64::MAX - i),
                3 => Value::Float(i64::MAX as f64),
                4 => Value::Str(format!("{}", i * 37 % 101)),
                5 => Value::Bool(i % 3 == 0),
                6 => Value::List(vec![Value::Int(i % 5), Value::Nil].into()),
                _ => Value::Float((i * 37 % 101) as f64 / 4.0),
            })
            .collect();
        for order in [value_order, value_order_down] {
            let mut sorted = values.clone();
            sorted.sort_by(order);
            for (i, a) in sorted.iter().enumerate() {
                assert!(sorted[i..].iter().all(|b| order(a, b) != Ordering::Greater));
            }
        }
        let two_53 = 1i64 << 53;
        assert_eq!(
            value_order(&Value::Int(two_53 + 1), &Value::Float(two_53 as f64)),
            Ordering::Greater
        );
        assert_eq!(
            value_order(&Value::Int(-2), &Value::Float(-1.5)),
            Ordering::Less
        );
        assert_eq!(
            value_order(&Value::Int(-1), &Value::Float(-1.5)),
            Ordering::Greater
        );
    }

    #[test]
    fn a_comparison_of_a_script_sorts_whatever_it_says() {
        for n in [0, 1, 2, 3, 7, 64, 100] {
            let items: Vec<i64> = (0..n).map(|i| i * 37 % 101).collect();
            let mut expected = items.clone();
            expected.sort();
            let sorted = sort_with(items.clone(), |a, b| Ok(a.cmp(b))).unwrap();
            assert_eq!(sorted, expected);
            let mut all = sort_with(items.clone(), |_, _| Ok(Ordering::Less)).unwrap();
            all.sort();
            assert_eq!(all, expected);
        }
        let pairs: Vec<(i64, i64)> = (0..50).map(|i| (i % 3, i)).collect();
        let sorted = sort_with(pairs, |a, b| Ok(a.0.cmp(&b.0))).unwrap();
        assert!(sorted.windows(2).all(|p| p[0] < p[1]));
        let failed = sort_with(vec![2, 1], |_, _| {
            Err(BioLangError::type_error("no".to_string(), None))
        });
        assert!(failed.is_err());
    }
}
