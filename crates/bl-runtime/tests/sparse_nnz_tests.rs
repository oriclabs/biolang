//! sparse_row_nnz and sparse_col_nnz: values that are not zero, per row and
//! per column; a zero stored in the matrix does not count. sparse_row_sums
//! over some columns.

use bl_core::sparse_matrix::SparseMatrix;
use bl_core::value::Value;
use bl_runtime::sparse::call_sparse_builtin;

fn ints(v: Value) -> Vec<i64> {
    let Value::List(items) = v else {
        panic!("{v:?}")
    };
    items
        .iter()
        .map(|x| {
            if let Value::Int(n) = x {
                *n
            } else {
                panic!("{x:?}")
            }
        })
        .collect()
}

#[test]
fn counts_values_that_are_not_zero() {
    // cells by genes: cell 0 has two genes, cell 1 none, cell 2 three
    let mut m = SparseMatrix::from_dense(&[
        vec![1.0, 0.0, 5.0, 0.0],
        vec![0.0; 4],
        vec![2.0, 3.0, 0.0, 1.0],
    ]);
    let value = |m: &SparseMatrix| Value::SparseMatrix(std::sync::Arc::new(m.clone()));
    assert_eq!(
        ints(call_sparse_builtin("sparse_row_nnz", vec![value(&m)]).unwrap()),
        [2, 0, 3]
    );
    assert_eq!(
        ints(call_sparse_builtin("sparse_col_nnz", vec![value(&m)]).unwrap()),
        [2, 1, 1, 1]
    );
    // A stored zero is not counted
    m.data[0] = 0.0;
    assert_eq!(
        ints(call_sparse_builtin("sparse_row_nnz", vec![value(&m)]).unwrap()),
        [1, 0, 3]
    );
    assert!(call_sparse_builtin("sparse_row_nnz", vec![Value::Int(1)]).is_err());
    // Row sums over some columns: a gene set's counts in each cell
    let cols = Value::List(vec![Value::Int(0), Value::Int(3)].into());
    let Value::List(sums) = call_sparse_builtin("sparse_row_sums", vec![value(&m), cols]).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        sums.iter()
            .map(|v| if let Value::Float(f) = v {
                *f
            } else {
                panic!()
            })
            .collect::<Vec<_>>(),
        [0.0, 0.0, 3.0]
    );
    let bad = Value::List(vec![Value::Int(4)].into());
    assert!(call_sparse_builtin("sparse_row_sums", vec![value(&m), bad]).is_err());
}
