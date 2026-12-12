use std::fmt;

/// Row-major dense matrix of f64 values.
#[derive(Debug, Clone)]
pub struct Matrix {
    pub data: Vec<f64>,
    pub nrow: usize,
    pub ncol: usize,
    pub row_names: Option<Vec<String>>,
    pub col_names: Option<Vec<String>>,
    /// For a design matrix, the categories of each factor, the reference
    /// first: a reference has no column, so nothing else says its name. Kept
    /// by `model_matrix`, not part of equality, and gone from a matrix made
    /// from this one.
    pub levels: Option<Vec<(String, Vec<String>)>>,
}

impl Matrix {
    pub fn new(data: Vec<f64>, nrow: usize, ncol: usize) -> Result<Self, String> {
        if data.len() != nrow * ncol {
            return Err(format!(
                "data length {} != nrow({}) * ncol({})",
                data.len(),
                nrow,
                ncol
            ));
        }
        Ok(Self {
            data,
            nrow,
            ncol,
            row_names: None,
            col_names: None,
            levels: None,
        })
    }

    pub fn zeros(nrow: usize, ncol: usize) -> Self {
        Self {
            data: vec![0.0; nrow * ncol],
            nrow,
            ncol,
            row_names: None,
            col_names: None,
            levels: None,
        }
    }

    pub fn identity(n: usize) -> Self {
        let mut data = vec![0.0; n * n];
        for i in 0..n {
            data[i * n + i] = 1.0;
        }
        Self {
            data,
            nrow: n,
            ncol: n,
            row_names: None,
            col_names: None,
            levels: None,
        }
    }

    pub fn get(&self, i: usize, j: usize) -> f64 {
        self.data[i * self.ncol + j]
    }

    pub fn set(&mut self, i: usize, j: usize, v: f64) {
        self.data[i * self.ncol + j] = v;
    }

    pub fn row(&self, i: usize) -> Vec<f64> {
        let start = i * self.ncol;
        self.data[start..start + self.ncol].to_vec()
    }

    pub fn col(&self, j: usize) -> Vec<f64> {
        (0..self.nrow)
            .map(|i| self.data[i * self.ncol + j])
            .collect()
    }

    pub fn transpose(&self) -> Self {
        let mut data = vec![0.0; self.nrow * self.ncol];
        for i in 0..self.nrow {
            for j in 0..self.ncol {
                data[j * self.nrow + i] = self.data[i * self.ncol + j];
            }
        }
        Self {
            data,
            nrow: self.ncol,
            ncol: self.nrow,
            row_names: self.col_names.clone(),
            col_names: self.row_names.clone(),
            levels: None,
        }
    }

    pub fn add(&self, other: &Self) -> Result<Self, String> {
        if self.nrow != other.nrow || self.ncol != other.ncol {
            return Err("dimension mismatch for add".into());
        }
        let data: Vec<f64> = self
            .data
            .iter()
            .zip(&other.data)
            .map(|(a, b)| a + b)
            .collect();
        Ok(Self {
            data,
            nrow: self.nrow,
            ncol: self.ncol,
            row_names: self.row_names.clone(),
            col_names: self.col_names.clone(),
            levels: None,
        })
    }

    pub fn sub(&self, other: &Self) -> Result<Self, String> {
        if self.nrow != other.nrow || self.ncol != other.ncol {
            return Err("dimension mismatch for sub".into());
        }
        let data: Vec<f64> = self
            .data
            .iter()
            .zip(&other.data)
            .map(|(a, b)| a - b)
            .collect();
        Ok(Self {
            data,
            nrow: self.nrow,
            ncol: self.ncol,
            row_names: self.row_names.clone(),
            col_names: self.col_names.clone(),
            levels: None,
        })
    }

    pub fn mul_elementwise(&self, other: &Self) -> Result<Self, String> {
        if self.nrow != other.nrow || self.ncol != other.ncol {
            return Err("dimension mismatch for mul".into());
        }
        let data: Vec<f64> = self
            .data
            .iter()
            .zip(&other.data)
            .map(|(a, b)| a * b)
            .collect();
        Ok(Self {
            data,
            nrow: self.nrow,
            ncol: self.ncol,
            row_names: self.row_names.clone(),
            col_names: self.col_names.clone(),
            levels: None,
        })
    }

    pub fn scale(&self, s: f64) -> Self {
        let data: Vec<f64> = self.data.iter().map(|v| v * s).collect();
        Self {
            data,
            nrow: self.nrow,
            ncol: self.ncol,
            row_names: self.row_names.clone(),
            col_names: self.col_names.clone(),
            levels: None,
        }
    }

    /// Matrix multiplication (dot product).
    pub fn dot(&self, other: &Self) -> Result<Self, String> {
        if self.ncol != other.nrow {
            return Err(format!(
                "dot: incompatible dimensions {}x{} and {}x{}",
                self.nrow, self.ncol, other.nrow, other.ncol
            ));
        }
        let mut data = vec![0.0; self.nrow * other.ncol];
        for i in 0..self.nrow {
            for j in 0..other.ncol {
                let mut sum = 0.0;
                for k in 0..self.ncol {
                    sum += self.get(i, k) * other.get(k, j);
                }
                data[i * other.ncol + j] = sum;
            }
        }
        Ok(Self {
            data,
            nrow: self.nrow,
            ncol: other.ncol,
            row_names: self.row_names.clone(),
            col_names: other.col_names.clone(),
            levels: None,
        })
    }

    pub fn row_sums(&self) -> Vec<f64> {
        (0..self.nrow)
            .map(|i| {
                let start = i * self.ncol;
                self.data[start..start + self.ncol].iter().sum()
            })
            .collect()
    }

    pub fn col_sums(&self) -> Vec<f64> {
        (0..self.ncol).map(|j| self.col(j).iter().sum()).collect()
    }

    pub fn row_means(&self) -> Vec<f64> {
        self.row_sums()
            .into_iter()
            .map(|s| s / self.ncol as f64)
            .collect()
    }

    pub fn col_means(&self) -> Vec<f64> {
        self.col_sums()
            .into_iter()
            .map(|s| s / self.nrow as f64)
            .collect()
    }

    /// Matrix trace (sum of diagonal elements). Requires square matrix.
    pub fn trace(&self) -> Result<f64, String> {
        if self.nrow != self.ncol {
            return Err(format!(
                "trace requires square matrix, got {}x{}",
                self.nrow, self.ncol
            ));
        }
        Ok((0..self.nrow).map(|i| self.get(i, i)).sum())
    }

    /// Frobenius norm (sqrt of sum of squared elements).
    pub fn norm(&self) -> f64 {
        self.data.iter().map(|v| v * v).sum::<f64>().sqrt()
    }

    /// Determinant via LU decomposition (partial pivoting). Requires square matrix.
    #[allow(clippy::needless_range_loop)]
    pub fn determinant(&self) -> Result<f64, String> {
        if self.nrow != self.ncol {
            return Err(format!(
                "determinant requires square matrix, got {}x{}",
                self.nrow, self.ncol
            ));
        }
        let n = self.nrow;
        if n == 0 {
            return Ok(1.0);
        }
        // Work on a copy
        let mut a: Vec<Vec<f64>> = (0..n).map(|i| self.row(i)).collect();
        let mut sign = 1.0;
        for col in 0..n {
            // Partial pivoting
            let mut max_row = col;
            let mut max_val = a[col][col].abs();
            for row in (col + 1)..n {
                let abs_val = a[row][col].abs();
                if abs_val > max_val {
                    max_val = abs_val;
                    max_row = row;
                }
            }
            if max_val < 1e-15 {
                return Ok(0.0);
            }
            if max_row != col {
                a.swap(col, max_row);
                sign = -sign;
            }
            let pivot = a[col][col];
            for row in (col + 1)..n {
                let factor = a[row][col] / pivot;
                let pivot_row = a[col].clone();
                for (j, pv) in pivot_row.iter().enumerate().skip(col) {
                    a[row][j] -= factor * pv;
                }
            }
        }
        let det: f64 = (0..n).map(|i| a[i][i]).product::<f64>() * sign;
        Ok(det)
    }

    /// Matrix inverse via Gauss-Jordan elimination. Requires square, non-singular matrix.
    #[allow(clippy::needless_range_loop)]
    pub fn inverse(&self) -> Result<Self, String> {
        if self.nrow != self.ncol {
            return Err(format!(
                "inverse requires square matrix, got {}x{}",
                self.nrow, self.ncol
            ));
        }
        let n = self.nrow;
        // Augmented matrix [A | I]
        let mut aug: Vec<Vec<f64>> = (0..n)
            .map(|i| {
                let mut row = self.row(i);
                let mut id = vec![0.0; n];
                id[i] = 1.0;
                row.extend(id);
                row
            })
            .collect();

        for col in 0..n {
            // Partial pivoting
            let mut max_row = col;
            let mut max_val = aug[col][col].abs();
            for row in (col + 1)..n {
                let abs_val = aug[row][col].abs();
                if abs_val > max_val {
                    max_val = abs_val;
                    max_row = row;
                }
            }
            if max_val < 1e-15 {
                return Err("matrix is singular".into());
            }
            if max_row != col {
                aug.swap(col, max_row);
            }
            let pivot = aug[col][col];
            for val in &mut aug[col] {
                *val /= pivot;
            }
            for row in 0..n {
                if row == col {
                    continue;
                }
                let factor = aug[row][col];
                let pivot_row = aug[col].clone();
                for (j, pv) in pivot_row.iter().enumerate() {
                    aug[row][j] -= factor * pv;
                }
            }
        }

        let data: Vec<f64> = aug.iter().flat_map(|row| row[n..].to_vec()).collect();
        Self::new(data, n, n)
    }

    /// Solve linear system Ax = b. A must be square, b is a column vector.
    #[allow(clippy::needless_range_loop)]
    pub fn solve(&self, b: &[f64]) -> Result<Vec<f64>, String> {
        if self.nrow != self.ncol {
            return Err(format!(
                "solve requires square matrix, got {}x{}",
                self.nrow, self.ncol
            ));
        }
        if b.len() != self.nrow {
            return Err(format!(
                "solve: b length {} != matrix rows {}",
                b.len(),
                self.nrow
            ));
        }
        let n = self.nrow;
        // Augmented [A | b]
        let mut aug: Vec<Vec<f64>> = (0..n)
            .map(|i| {
                let mut row = self.row(i);
                row.push(b[i]);
                row
            })
            .collect();

        for col in 0..n {
            let mut max_row = col;
            let mut max_val = aug[col][col].abs();
            for row in (col + 1)..n {
                let abs_val = aug[row][col].abs();
                if abs_val > max_val {
                    max_val = abs_val;
                    max_row = row;
                }
            }
            if max_val < 1e-15 {
                return Err("matrix is singular".into());
            }
            if max_row != col {
                aug.swap(col, max_row);
            }
            let pivot = aug[col][col];
            for val in &mut aug[col] {
                *val /= pivot;
            }
            for row in 0..n {
                if row == col {
                    continue;
                }
                let factor = aug[row][col];
                let pivot_row = aug[col].clone();
                for (j, pv) in pivot_row.iter().enumerate() {
                    aug[row][j] -= factor * pv;
                }
            }
        }

        Ok(aug.iter().map(|row| row[n]).collect())
    }

    /// Eigenvalues and eigenvectors of a real symmetric matrix, largest
    /// eigenvalue first. Returns (eigenvalues, eigenvector_matrix), where
    /// column k is the unit eigenvector of eigenvalue k.
    pub fn eigen(&self) -> Result<(Vec<f64>, Self), String> {
        if self.nrow != self.ncol {
            return Err(format!(
                "eigen requires square matrix, got {}x{}",
                self.nrow, self.ncol
            ));
        }
        let n = self.nrow;
        if n == 0 {
            return Ok((vec![], Self::zeros(0, 0)));
        }
        let rows: Vec<Vec<f64>> = (0..n).map(|i| self.row(i)).collect();
        // NaN compares false with everything, so it would pass the symmetry
        // test below and come back as an "eigenvalue".
        if rows.iter().flatten().any(|x| !x.is_finite()) {
            return Err("eigen requires finite values; the matrix has NaN or infinity".to_string());
        }
        let scale = rows.iter().flatten().fold(0.0_f64, |m, x| m.max(x.abs()));
        for i in 0..n {
            for j in (i + 1)..n {
                if (rows[i][j] - rows[j][i]).abs() > 1e-9 * scale.max(1.0) {
                    return Err(format!(
                        "eigen requires a symmetric matrix; entries [{i}, {j}] and [{j}, {i}] differ"
                    ));
                }
            }
        }
        let (values, vectors) = bio_core::stats_ops::symmetric_eigen(&rows);
        let mut data = vec![0.0; n * n];
        for (k, vector) in vectors.iter().enumerate() {
            for (i, x) in vector.iter().enumerate() {
                data[i * n + k] = *x;
            }
        }
        Ok((values, Self::new(data, n, n)?))
    }

    /// Singular Value Decomposition: A = U * S * V^T
    /// Returns (U, singular_values, Vt).
    pub fn svd(&self) -> Result<(Self, Vec<f64>, Self), String> {
        let m = self.nrow;
        let n = self.ncol;
        // Compute A^T * A
        let at = self.transpose();
        let ata = at.dot(self)?;

        // Eigendecompose A^T * A
        let (eigenvalues, v_mat) = ata.eigen()?;

        // Singular values = sqrt of eigenvalues (clamp negatives from numerical error)
        let singular_unsorted: Vec<f64> = eigenvalues
            .iter()
            .map(|&e| if e > 0.0 { e.sqrt() } else { 0.0 })
            .collect();

        // Sort by descending singular value
        let mut indices: Vec<usize> = (0..n).collect();
        indices.sort_by(|&a, &b| {
            singular_unsorted[b]
                .partial_cmp(&singular_unsorted[a])
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let singular: Vec<f64> = indices.iter().map(|&i| singular_unsorted[i]).collect();

        // Reorder V columns
        let mut v_data = vec![0.0; n * n];
        for (new_j, &old_j) in indices.iter().enumerate() {
            for i in 0..n {
                v_data[i * n + new_j] = v_mat.get(i, old_j);
            }
        }
        let v_sorted = Self::new(v_data, n, n)?;
        let vt = v_sorted.transpose();

        // U = A * V * S^{-1}
        let av = self.dot(&v_sorted)?;
        let mut u_data = vec![0.0; m * n];
        for i in 0..m {
            for j in 0..n {
                if singular[j] > 1e-14 {
                    u_data[i * n + j] = av.get(i, j) / singular[j];
                }
            }
        }
        let u = Self::new(u_data, m, n)?;

        Ok((u, singular, vt))
    }

    /// Matrix rank (number of singular values above threshold).
    pub fn rank(&self) -> Result<usize, String> {
        let (_, singular, _) = self.svd()?;
        let threshold = singular.first().copied().unwrap_or(0.0) * 1e-10;
        Ok(singular.iter().filter(|&&s| s > threshold).count())
    }
}

impl fmt::Display for Matrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Matrix: {}x{}", self.nrow, self.ncol)?;
        let show = self.nrow.min(10);
        for i in 0..show {
            let row: Vec<String> = self.row(i).iter().map(|v| format!("{v:.4}")).collect();
            writeln!(f, " [{}]", row.join(", "))?;
        }
        if self.nrow > 10 {
            write!(f, " # {} more rows", self.nrow - 10)?;
        }
        Ok(())
    }
}

impl PartialEq for Matrix {
    fn eq(&self, other: &Self) -> bool {
        self.nrow == other.nrow
            && self.ncol == other.ncol
            && self.data.len() == other.data.len()
            && self
                .data
                .iter()
                .zip(&other.data)
                .all(|(a, b)| (a - b).abs() < 1e-10)
    }
}
