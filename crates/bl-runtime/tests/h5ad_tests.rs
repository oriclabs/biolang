//! .h5ad and 10x .h5 read against files anndata and h5py wrote, with the
//! values anndata reads back from them (fixtures/h5ad/expected.json; see
//! make_fixtures.py): dense, CSR and CSC X, gzip and LZF, the newest HDF5
//! layout, many chunks with shuffle and checksums, raw, layers, obsm, every
//! obs column encoding, the layout anndata used before 0.7, and Cell Ranger
//! 2 and 3 matrices.

use bl_core::value::{RecordMap, Table, Value};
use bl_runtime::h5ad::call_h5ad_builtin;
use serde_json::Value as Json;

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/h5ad/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn expected() -> Json {
    serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap()
}

fn call(name: &str, args: Vec<Value>) -> bl_core::error::Result<Value> {
    call_h5ad_builtin(name, args)
}

fn read(name: &str, file: &str) -> RecordMap {
    match call(name, vec![Value::Str(fixture(file))]) {
        Ok(Value::Record(r)) => (*r).clone(),
        Ok(other) => panic!("{file}: not a record: {other}"),
        Err(e) => panic!("{file}: {e}"),
    }
}

fn read_with(name: &str, file: &str, options: &[(&str, Value)]) -> RecordMap {
    let mut record = RecordMap::new();
    for (key, value) in options {
        record.insert(key.to_string(), value.clone());
    }
    match call(
        name,
        vec![Value::Str(fixture(file)), Value::Record(record.into())],
    ) {
        Ok(Value::Record(r)) => (*r).clone(),
        Ok(other) => panic!("{file}: not a record: {other}"),
        Err(e) => panic!("{file}: {e}"),
    }
}

fn message(result: bl_core::error::Result<Value>) -> String {
    match result {
        Ok(v) => panic!("expected an error, got {v}"),
        Err(e) => e.to_string(),
    }
}

fn field<'a>(r: &'a RecordMap, key: &str) -> &'a Value {
    r.get(key)
        .unwrap_or_else(|| panic!("no field {key} in {:?}", r.keys().collect::<Vec<_>>()))
}

fn record(v: &Value) -> &RecordMap {
    match v {
        Value::Record(r) => r,
        other => panic!("not a record: {other}"),
    }
}

fn table(v: &Value) -> &Table {
    match v {
        Value::Table(t) => t,
        other => panic!("not a table: {other}"),
    }
}

fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::Str(s) => s.clone(),
                other => panic!("not a string: {other}"),
            })
            .collect(),
        other => panic!("not a list: {other}"),
    }
}

/// Rows of a matrix value, dense or sparse.
fn dense(v: &Value) -> Vec<Vec<f64>> {
    match v {
        Value::Matrix(m) => (0..m.nrow)
            .map(|r| m.data[r * m.ncol..(r + 1) * m.ncol].to_vec())
            .collect(),
        Value::SparseMatrix(s) => {
            let mut rows = vec![vec![0.0; s.ncol]; s.nrow];
            for (r, row) in rows.iter_mut().enumerate() {
                for k in s.indptr[r]..s.indptr[r + 1] {
                    row[s.indices[k]] = s.data[k];
                }
            }
            rows
        }
        other => panic!("not a matrix: {other}"),
    }
}

/// The expected matrix: rows, or CSR triplets for large ones.
fn expected_rows(want: &Json, nrow: usize, ncol: usize) -> Vec<Vec<f64>> {
    if let Some(indptr) = want.get("indptr") {
        let indptr: Vec<usize> = serde_json::from_value(indptr.clone()).unwrap();
        let indices: Vec<usize> = serde_json::from_value(want["indices"].clone()).unwrap();
        let data: Vec<f64> = serde_json::from_value(want["data"].clone()).unwrap();
        let mut rows = vec![vec![0.0; ncol]; nrow];
        for r in 0..nrow {
            for k in indptr[r]..indptr[r + 1] {
                rows[r][indices[k]] = data[k];
            }
        }
        return rows;
    }
    serde_json::from_value(want.clone()).unwrap()
}

fn assert_matrix(got: &Value, want: &Json, what: &str) {
    let rows = dense(got);
    let ncol = rows.first().map(Vec::len).unwrap_or(0);
    let want = expected_rows(want, rows.len(), ncol);
    // serde_json parses floats to within an ulp, not exactly.
    let close = rows.len() == want.len()
        && rows.iter().zip(&want).all(|(a, b)| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| (x - y).abs() <= 1e-14 * y.abs().max(1.0))
        });
    assert!(close, "{what}:\n got {rows:?}\nwant {want:?}");
}

/// pandas' missing values (None, and NaN) are BioLang's nil.
fn json_cell(want: &Json) -> Value {
    match want {
        Json::Null => Value::Nil,
        Json::String(s) if s == "NaN" => Value::Nil,
        Json::String(s) => Value::Str(s.clone()),
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) if n.is_i64() => Value::Int(n.as_i64().unwrap()),
        Json::Number(n) => Value::Float(n.as_f64().unwrap()),
        other => panic!("unexpected {other}"),
    }
}

fn column<'a>(t: &'a Table, name: &str) -> Vec<&'a Value> {
    let i = t
        .columns
        .iter()
        .position(|c| c == name)
        .unwrap_or_else(|| panic!("no column {name} in {:?}", t.columns));
    t.rows.iter().map(|row| &row[i]).collect()
}

fn assert_frame(got: &Value, want: &Json, index_column: &str, what: &str) {
    let t = table(got);
    let order: Vec<String> = serde_json::from_value(want["order"].clone()).unwrap();
    let mut columns = vec![index_column.to_string()];
    columns.extend(order.iter().cloned());
    assert_eq!(t.columns, columns, "{what} columns");
    let index: Vec<String> = serde_json::from_value(want["index"].clone()).unwrap();
    let got_index: Vec<String> = column(t, index_column)
        .into_iter()
        .map(|v| match v {
            Value::Str(s) => s.clone(),
            other => panic!("{what} index: {other}"),
        })
        .collect();
    assert_eq!(got_index, index, "{what} index");
    for name in &order {
        let values: Vec<Value> = want["columns"][name]
            .as_array()
            .unwrap()
            .iter()
            .map(json_cell)
            .collect();
        let got_values: Vec<Value> = column(t, name).into_iter().cloned().collect();
        assert_eq!(got_values, values, "{what} column {name}");
    }
}

const H5AD: [&str; 8] = [
    "dense.h5ad",
    "csr_gzip.h5ad",
    "csc.h5ad",
    "lzf.h5ad",
    "raw.h5ad",
    "latest.h5ad",
    "chunked.h5ad",
    // Before anndata 0.7: compound obs, var and obsm, categories in uns.
    "legacy.h5ad",
];

#[test]
fn every_layout_reads_as_anndata_reads_it() {
    let all = expected();
    for file in H5AD {
        let want = &all[file];
        let got = read("read_h5ad", file);
        let shape: Vec<usize> = serde_json::from_value(want["shape"].clone()).unwrap();
        assert_eq!(
            field(&got, "n_cells"),
            &Value::Int(shape[0] as i64),
            "{file}"
        );
        assert_eq!(
            field(&got, "n_genes"),
            &Value::Int(shape[1] as i64),
            "{file}"
        );
        let sparse = want["x_sparse"].as_bool().unwrap();
        assert_eq!(field(&got, "is_sparse"), &Value::Bool(sparse), "{file}");
        assert!(
            matches!(
                (sparse, field(&got, "matrix")),
                (true, Value::SparseMatrix(_)) | (false, Value::Matrix(_))
            ),
            "{file}: matrix kind"
        );
        assert_matrix(field(&got, "matrix"), &want["X"], &format!("{file} X"));

        let barcodes: Vec<String> = serde_json::from_value(want["obs"]["index"].clone()).unwrap();
        let genes: Vec<String> = serde_json::from_value(want["var"]["index"].clone()).unwrap();
        assert_eq!(strings(field(&got, "barcodes")), barcodes, "{file}");
        assert_eq!(strings(field(&got, "genes")), genes, "{file}");
        assert_frame(
            field(&got, "obs"),
            &want["obs"],
            "barcode",
            &format!("{file} obs"),
        );
        assert_frame(
            field(&got, "var"),
            &want["var"],
            "gene",
            &format!("{file} var"),
        );

        // The matrix carries its names, as read_10x_sparse's does.
        if let Value::SparseMatrix(s) = field(&got, "matrix") {
            assert_eq!(s.row_names.as_deref(), Some(&barcodes[..]), "{file}");
            assert_eq!(s.col_names.as_deref(), Some(&genes[..]), "{file}");
        }
        if let Value::Matrix(m) = field(&got, "matrix") {
            assert_eq!(m.row_names.as_deref(), Some(&barcodes[..]), "{file}");
            assert_eq!(m.col_names.as_deref(), Some(&genes[..]), "{file}");
        }

        let layers = record(field(&got, "layers"));
        assert_matrix(field(layers, "X"), &want["X"], &format!("{file} layers.X"));
        let want_layers = want["layers"].as_object().unwrap();
        assert_eq!(layers.len(), want_layers.len() + 1, "{file} layers");
        for (name, matrix) in want_layers {
            assert_matrix(field(layers, name), matrix, &format!("{file} layer {name}"));
        }
        let obsm = record(field(&got, "obsm"));
        let want_obsm = want["obsm"].as_object().unwrap();
        assert_eq!(obsm.len(), want_obsm.len(), "{file} obsm");
        for (name, matrix) in want_obsm {
            assert_matrix(field(obsm, name), matrix, &format!("{file} obsm {name}"));
        }

        match want.get("raw") {
            Some(raw) => {
                let got_raw = record(field(&got, "raw"));
                assert_matrix(field(got_raw, "matrix"), &raw["X"], &format!("{file} raw"));
                let raw_genes: Vec<String> =
                    serde_json::from_value(raw["var"]["index"].clone()).unwrap();
                assert_eq!(strings(field(got_raw, "genes")), raw_genes, "{file}");
                assert_frame(
                    field(got_raw, "var"),
                    &raw["var"],
                    "gene",
                    &format!("{file} raw var"),
                );
            }
            // An absent raw, including the empty placeholder write_elem leaves.
            None => assert!(!got.contains_key("raw"), "{file}: unexpected raw"),
        }
    }
}

#[test]
fn options_leave_out_what_is_not_wanted() {
    let got = read_with(
        "read_h5ad",
        "raw.h5ad",
        &[
            ("layers", Value::Bool(false)),
            ("raw", Value::Bool(false)),
            ("obsm", Value::Bool(false)),
        ],
    );
    assert_eq!(record(field(&got, "layers")).len(), 1, "only X");
    assert!(!got.contains_key("raw"));
    assert!(record(field(&got, "obsm")).is_empty());

    let mut bad = RecordMap::new();
    bad.insert("layer".into(), Value::Bool(false));
    let m = message(call(
        "read_h5ad",
        vec![Value::Str(fixture("dense.h5ad")), Value::Record(bad.into())],
    ));
    assert!(m.contains("no option 'layer'"), "{m}");
    let m = message(call(
        "read_h5ad",
        vec![Value::Str(fixture("dense.h5ad")), Value::Int(1)],
    ));
    assert!(m.contains("options"), "{m}");
}

#[test]
fn cell_ranger_matrices_read_as_scanpy_reads_them() {
    let all = expected();
    for file in ["tenx_v3.h5", "tenx_v2.h5"] {
        let want = &all[file];
        let rows: Vec<Vec<f64>> = serde_json::from_value(want["X"].clone()).unwrap();
        let names: Vec<String> = serde_json::from_value(want["name"].clone()).unwrap();
        let ids: Vec<String> = serde_json::from_value(want["id"].clone()).unwrap();
        let barcodes: Vec<String> = serde_json::from_value(want["barcodes"].clone()).unwrap();
        // Gene Expression only by default, as scanpy's gex_only=True.
        let gex: Vec<usize> = match want.get("feature_type") {
            Some(types) => types
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .filter(|(_, t)| t.as_str() == Some("Gene Expression"))
                .map(|(i, _)| i)
                .collect(),
            None => (0..names.len()).collect(),
        };
        let pick =
            |v: &[String], keep: &[usize]| keep.iter().map(|&i| v[i].clone()).collect::<Vec<_>>();
        let cols = |keep: &[usize]| -> Vec<Vec<f64>> {
            rows.iter()
                .map(|r| keep.iter().map(|&i| r[i]).collect())
                .collect()
        };

        let got = read("read_10x_h5", file);
        assert!(
            matches!(field(&got, "matrix"), Value::SparseMatrix(_)),
            "{file}"
        );
        assert_eq!(dense(field(&got, "matrix")), cols(&gex), "{file}");
        assert_eq!(strings(field(&got, "genes")), pick(&names, &gex), "{file}");
        assert_eq!(strings(field(&got, "barcodes")), barcodes, "{file}");
        assert_eq!(field(&got, "n_cells"), &Value::Int(barcodes.len() as i64));
        assert_eq!(field(&got, "n_genes"), &Value::Int(gex.len() as i64));
        let var = table(field(&got, "var"));
        assert_eq!(
            column(var, "gene_id")
                .into_iter()
                .cloned()
                .collect::<Vec<_>>(),
            pick(&ids, &gex)
                .into_iter()
                .map(Value::Str)
                .collect::<Vec<_>>(),
            "{file}"
        );
        assert_eq!(
            column(table(field(&got, "obs")), "barcode").len(),
            barcodes.len()
        );
        assert_eq!(
            dense(field(record(field(&got, "layers")), "counts")),
            cols(&gex),
            "{file}"
        );

        // Every feature, and IDs as names.
        let every: Vec<usize> = (0..names.len()).collect();
        let got = read_with(
            "read_10x_h5",
            file,
            &[
                ("gex_only", Value::Bool(false)),
                ("gene_column", Value::Int(1)),
            ],
        );
        assert_eq!(dense(field(&got, "matrix")), cols(&every), "{file}");
        assert_eq!(strings(field(&got, "genes")), ids, "{file}");
        if let Some(types) = want.get("feature_type") {
            let types: Vec<Value> = types
                .as_array()
                .unwrap()
                .iter()
                .map(|t| Value::Str(t.as_str().unwrap().into()))
                .collect();
            let var = table(field(&got, "var"));
            assert_eq!(
                column(var, "feature_type")
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>(),
                types
            );
        }
    }
}

#[test]
fn a_genome_is_chosen_or_explained() {
    let got = read_with(
        "read_10x_h5",
        "tenx_v2.h5",
        &[("genome", Value::Str("GRCh38".into()))],
    );
    assert_eq!(field(&got, "n_genes"), &Value::Int(5));
    let mut options = RecordMap::new();
    options.insert("genome".into(), Value::Str("mm10".into()));
    for file in ["tenx_v2.h5", "tenx_v3.h5"] {
        let m = message(call(
            "read_10x_h5",
            vec![
                Value::Str(fixture(file)),
                Value::Record(options.clone().into()),
            ],
        ));
        assert!(m.contains("mm10") && m.contains("GRCh38"), "{file}: {m}");
    }
}

#[test]
fn the_wrong_kind_of_file_is_explained() {
    // A Cell Ranger matrix given to read_h5ad, and the other way round.
    let m = message(call("read_h5ad", vec![Value::Str(fixture("tenx_v3.h5"))]));
    assert!(m.contains("read_10x_h5"), "{m}");
    let m = message(call("read_10x_h5", vec![Value::Str(fixture("dense.h5ad"))]));
    assert!(m.contains("read_h5ad"), "{m}");
    // Not HDF5 at all, and missing.
    let m = message(call(
        "read_h5ad",
        vec![Value::Str(fixture("expected.json"))],
    ));
    assert!(m.contains("not an HDF5 file"), "{m}");
    let m = message(call("read_h5ad", vec![Value::Str(fixture("absent.h5ad"))]));
    assert!(m.contains("absent.h5ad"), "{m}");
    let m = message(call("read_10x_h5", vec![Value::Str(fixture("absent.h5"))]));
    assert!(m.contains("absent.h5"), "{m}");
}

#[test]
fn damage_is_an_error_never_a_crash() {
    let dir = std::env::temp_dir().join(format!("bl-h5ad-damage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for file in [
        "csr_gzip.h5ad",
        "lzf.h5ad",
        "latest.h5ad",
        "chunked.h5ad",
        "legacy.h5ad",
        "tenx_v3.h5",
    ] {
        let bytes = std::fs::read(fixture(file)).unwrap();
        let func = if file.ends_with(".h5") {
            "read_10x_h5"
        } else {
            "read_h5ad"
        };
        let mut cases: Vec<Vec<u8>> = Vec::new();
        for cut in [64, 512, bytes.len() / 3, bytes.len() / 2, bytes.len() - 100] {
            cases.push(bytes[..cut].to_vec());
        }
        // Flip bytes across the file: headers, heaps, B-trees, chunk data.
        let mut i = 48;
        while i < bytes.len() {
            let mut damaged = bytes.clone();
            for b in &mut damaged[i..(i + 8).min(bytes.len())] {
                *b ^= 0xA5;
            }
            cases.push(damaged);
            i += bytes.len() / 97 + 1;
        }
        for (n, case) in cases.iter().enumerate() {
            let path = dir.join(format!("{n}-{file}"));
            std::fs::write(&path, case).unwrap();
            let path = path.to_string_lossy().replace('\\', "/");
            let outcome = std::panic::catch_unwind(|| {
                let _ = call(func, vec![Value::Str(path.clone())]);
            });
            assert!(outcome.is_ok(), "{file} case {n} panicked");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_folder_readers_take_these_files_too() {
    use bl_runtime::anndata_zarr::call_anndata_builtin;
    use bl_runtime::singlecell::call_singlecell_builtin;
    let want = read("read_h5ad", "csr_gzip.h5ad");
    let got = match call_anndata_builtin("read_anndata", vec![Value::Str(fixture("csr_gzip.h5ad"))])
    {
        Ok(Value::Record(r)) => (*r).clone(),
        other => panic!("read_anndata: {other:?}"),
    };
    assert_eq!(got, want);

    let sparse = read("read_10x_h5", "tenx_v3.h5");
    let got =
        match call_singlecell_builtin("read_10x_sparse", vec![Value::Str(fixture("tenx_v3.h5"))]) {
            Ok(Value::Record(r)) => (*r).clone(),
            other => panic!("read_10x_sparse: {other:?}"),
        };
    assert_eq!(got, sparse);
    // read_10x is dense, as for a folder, and takes gene_column.
    let got = match call_singlecell_builtin(
        "read_10x",
        vec![Value::Str(fixture("tenx_v3.h5")), Value::Int(1)],
    ) {
        Ok(Value::Record(r)) => (*r).clone(),
        other => panic!("read_10x: {other:?}"),
    };
    assert!(matches!(field(&got, "matrix"), Value::List(_)));
    assert_eq!(
        dense(&Value::SparseMatrix(match field(&sparse, "matrix") {
            Value::SparseMatrix(s) => s.clone(),
            _ => unreachable!(),
        })),
        list_rows(field(&got, "matrix"))
    );
    assert_eq!(field(&got, "is_sparse"), &Value::Bool(false));
    assert!(strings(field(&got, "genes"))
        .iter()
        .all(|g| g.starts_with("ENSG")));
}

fn list_rows(v: &Value) -> Vec<Vec<f64>> {
    match v {
        Value::List(rows) => rows
            .iter()
            .map(|row| match row {
                Value::List(cells) => cells
                    .iter()
                    .map(|c| match c {
                        Value::Float(f) => *f,
                        other => panic!("{other}"),
                    })
                    .collect(),
                other => panic!("{other}"),
            })
            .collect(),
        other => panic!("{other}"),
    }
}
