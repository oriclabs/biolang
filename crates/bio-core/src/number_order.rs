//! An order for numbers that has a place for NaN.
//!
//! `partial_cmp` gives no answer for NaN. A sort that calls it equal to every
//! number has no order at all: the result is scrambled, and Rust's sort may
//! stop with a panic.

use std::cmp::Ordering;

/// Compares numbers for a sort, with NaN last both ways, as R's `order()` does.
pub trait NumberOrder {
    /// The smallest first.
    fn order(&self, other: &Self) -> Ordering;
    /// The largest first: `a.order_down(&b)` puts `a` before a smaller `b`.
    fn order_down(&self, other: &Self) -> Ordering;
}

macro_rules! number_order {
    ($($number:ty),*) => {$(
        impl NumberOrder for $number {
            fn order(&self, other: &Self) -> Ordering {
                self.partial_cmp(other)
                    .unwrap_or_else(|| self.is_nan().cmp(&other.is_nan()))
            }

            fn order_down(&self, other: &Self) -> Ordering {
                other
                    .partial_cmp(self)
                    .unwrap_or_else(|| self.is_nan().cmp(&other.is_nan()))
            }
        }
    )*};
}

number_order!(f32, f64);

#[cfg(test)]
mod tests {
    use super::NumberOrder;

    #[test]
    fn nan_is_last_whichever_way_numbers_go() {
        // -NaN is what 0.0 / 0.0 gives on x86.
        let numbers = || vec![2.0, f64::NAN, -1.0, -f64::NAN, f64::INFINITY, 0.5];
        let mut up = numbers();
        up.sort_by(|a, b| a.order(b));
        assert_eq!(up[..4], [-1.0, 0.5, 2.0, f64::INFINITY]);
        assert!(up[4..].iter().all(|x| x.is_nan()));
        let mut down = numbers();
        down.sort_by(|a, b| a.order_down(b));
        assert_eq!(down[..4], [f64::INFINITY, 2.0, 0.5, -1.0]);
        assert!(down[4..].iter().all(|x| x.is_nan()));
    }

    #[test]
    fn a_long_list_with_nan_sorts() {
        let mut numbers: Vec<f64> = (0..500)
            .map(|i| {
                if i % 7 == 3 {
                    f64::NAN
                } else {
                    (i * 37 % 101) as f64
                }
            })
            .collect();
        numbers.sort_by(|a, b| a.order(b));
        let end = numbers.iter().position(|x| x.is_nan()).unwrap();
        assert!(numbers[..end].windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(numbers[end..].iter().all(|x| x.is_nan()));
    }
}
