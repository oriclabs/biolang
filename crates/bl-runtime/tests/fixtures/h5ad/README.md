# .h5ad and 10x .h5 fixtures

Written by `make_fixtures.py` with anndata 0.13.5 and h5py 3.16 (HDF5 2.0), so
`h5ad_tests.rs` checks BioLang's reader against files the reference tools
wrote. The data are random, generated with a fixed seed: no real cells.

| File | What it is |
|---|---|
| `dense.h5ad` | Dense X, with every obs column encoding: strings, categoricals (one ordered, one with a missing value and an unused category), integers, floats with NaN, booleans, nullable integers, booleans and strings, an unsigned column; layers (CSR and dense), obsm, varm |
| `csr_gzip.h5ad` | CSR X, gzip |
| `csc.h5ad` | CSC X |
| `lzf.h5ad` | CSR X, h5py's LZF filter |
| `raw.h5ad` | `raw` with more genes than X |
| `latest.h5ad` | The newest HDF5 layout (superblock 3, new-style groups and indexes), written with `libver="latest"`; its missing `raw` is the empty placeholder `write_elem` leaves |
| `chunked.h5ad` | 300 cells by 120 genes, X split into chunks of 100 with gzip, shuffle and Fletcher32 |
| `legacy.h5ad` | The layout anndata wrote before 0.7: obs, var and obsm as compound datasets (fixed and variable-length strings, sub-arrays), categories in `uns/<column>_categories`, `raw.X` and `raw.var` |
| `tenx_v3.h5` | A Cell Ranger 3+ matrix with an antibody feature, laid out and compressed as Cell Ranger writes it |
| `tenx_v2.h5` | A Cell Ranger 2 matrix (one group per genome) |
| `expected.json` | What `anndata.read_h5ad` reads from each `.h5ad`, and the matrices the 10x files were built from |

To regenerate: `python make_fixtures.py` in this folder, with anndata, h5py,
scipy, pandas and numpy installed.
