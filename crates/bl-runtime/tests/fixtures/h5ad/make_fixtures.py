"""Write the .h5ad and 10x .h5 fixtures and what the reference readers see in them.

Run in this folder with anndata, h5py, scipy, pandas and numpy installed:

    python make_fixtures.py

The .h5ad files are written by anndata itself, so they are what Scanpy users
have on disk. expected.json is what anndata.read_h5ad reads back from each
one, so the tests compare BioLang's reader with anndata's, not with this
script's intentions. The 10x files are written the way Cell Ranger writes
them (layout, string types, compression); their expected values are the
matrices built here.
"""

import json
import math

import anndata as ad
import h5py
import numpy as np
import pandas as pd
import scipy.sparse as sp

rng = np.random.default_rng(20261207)

N_CELLS, N_GENES = 7, 5
GENES = ["CD3E", "MS4A1", "LYZ", "MT-CO1", "NKG7"]
BARCODES = [f"AAACCTG{i:02d}-1" for i in range(N_CELLS)]


def counts(n_cells, n_genes, density=0.45):
    dense = rng.integers(1, 30, size=(n_cells, n_genes)).astype(np.float32)
    dense[rng.random((n_cells, n_genes)) > density] = 0
    return dense


def small_adata():
    x = counts(N_CELLS, N_GENES)
    obs = pd.DataFrame(index=pd.Index(BARCODES, name="cell_id"))
    obs["sample"] = ["s1", "s1", "s2", "s2", "s3", "s3", "s1"]
    # An unused category stays a category; it must not appear as a value.
    obs["cell_type"] = pd.Categorical(
        ["T", "B", "Mono", "T", "NK", "B", "T"],
        categories=["B", "Mono", "NK", "T", "DC"],
    )
    obs["stage"] = pd.Categorical(
        ["early", "late", None, "mid", "early", "late", "mid"],
        categories=["early", "mid", "late"],
        ordered=True,
    )
    obs["n_counts"] = x.sum(axis=1).astype(np.int64)
    obs["pct_mito"] = [1.5, 2.25, float("nan"), 0.0, 10.125, 3.0, 4.5]
    obs["is_doublet"] = [False, False, True, False, False, True, False]
    obs["batch_num"] = pd.array([1, 2, None, 2, 1, None, 3], dtype="Int64")
    obs["passed_qc"] = pd.array([True, None, False, True, True, False, None], dtype="boolean")
    obs["donor"] = pd.array(["d1", "d2", None, "d1", "d3", "d2", None], dtype="string")
    obs["umi_u32"] = np.array([5, 6, 7, 8, 9, 10, 11], dtype=np.uint32)

    var = pd.DataFrame(index=pd.Index(GENES, name="gene_symbol"))
    var["gene_ids"] = [f"ENSG0000000{i}" for i in range(N_GENES)]
    var["highly_variable"] = [True, False, True, False, True]
    var["means"] = np.array([0.5, 1.25, 2.0, 0.0, 3.5], dtype=np.float64)
    var["feature_types"] = pd.Categorical(["Gene Expression"] * N_GENES)

    adata = ad.AnnData(X=x, obs=obs, var=var)
    adata.layers["counts"] = sp.csr_matrix(x.astype(np.int32))
    adata.layers["dense_scaled"] = (x / 10.0).astype(np.float64)
    adata.obsm["X_pca"] = rng.normal(size=(N_CELLS, 3))
    adata.obsm["X_umap"] = rng.normal(size=(N_CELLS, 2)).astype(np.float32)
    adata.varm["PCs"] = rng.normal(size=(N_GENES, 3))
    adata.uns["title"] = "fixture"
    adata.uns["n_pcs"] = 3
    return adata


def with_raw(adata):
    # raw keeps more genes than X, as after highly-variable gene selection.
    full = adata.copy()
    extra = ad.AnnData(
        X=counts(N_CELLS, 2),
        obs=pd.DataFrame(index=adata.obs_names),
        var=pd.DataFrame(index=pd.Index(["GAPDH", "ACTB"], name="gene_symbol")),
    )
    extra.var["gene_ids"] = ["ENSG00000111640", "ENSG00000075624"]
    extra.var["highly_variable"] = [False, False]
    extra.var["means"] = [0.0, 0.0]
    extra.var["feature_types"] = pd.Categorical(["Gene Expression"] * 2)
    wide = ad.concat([full, extra], axis=1, merge="first")
    wide.obs = adata.obs.copy()
    adata.raw = wide
    return adata


def as_list(x):
    # Small matrices as rows; large ones as CSR triplets, to keep this file small.
    if x.shape[0] * x.shape[1] > 200:
        m = sp.csr_matrix(x)
        m.sort_indices()
        return {
            "indptr": m.indptr.tolist(),
            "indices": m.indices.tolist(),
            "data": m.data.astype(np.float64).tolist(),
        }
    if sp.issparse(x):
        x = x.toarray()
    return np.asarray(x, dtype=np.float64).tolist()


def column(series):
    out = []
    for value in series.tolist():
        if value is None or value is pd.NA:
            out.append(None)
        elif isinstance(value, float) and math.isnan(value):
            out.append("NaN")
        elif isinstance(value, (np.bool_, bool)):
            out.append(bool(value))
        elif isinstance(value, (np.integer,)):
            out.append(int(value))
        elif isinstance(value, (np.floating,)):
            out.append(float(value))
        else:
            out.append(value)
    return out


def frame(df):
    return {
        "index": [str(i) for i in df.index],
        "order": [str(name) for name in df.columns],
        "columns": {name: column(df[name]) for name in df.columns},
    }


def describe(path):
    adata = ad.read_h5ad(path)
    out = {
        "shape": list(adata.shape),
        "x_sparse": bool(sp.issparse(adata.X)),
        "X": as_list(adata.X),
        "obs": frame(adata.obs),
        "var": frame(adata.var),
        "layers": {name: as_list(m) for name, m in adata.layers.items() if name is not None},
        "obsm": {name: as_list(m) for name, m in adata.obsm.items()},
    }
    if adata.raw is not None:
        out["raw"] = {"X": as_list(adata.raw.X), "var": frame(adata.raw.var)}
    with h5py.File(path, "r") as f:
        out["superblock"] = f.id.get_create_plist().get_version()[0]
    return out


expected = {}

# Each layout and option a real file may have been written with.
base = small_adata()
base.write_h5ad("dense.h5ad")

csr = small_adata()
csr.X = sp.csr_matrix(csr.X)
csr.write_h5ad("csr_gzip.h5ad", compression="gzip")

csc = small_adata()
csc.X = sp.csc_matrix(csc.X)
csc.write_h5ad("csc.h5ad")

lzf = small_adata()
lzf.X = sp.csr_matrix(lzf.X)
lzf.write_h5ad("lzf.h5ad", compression="lzf")

raw = with_raw(small_adata())
raw.X = sp.csr_matrix(raw.X)
raw.write_h5ad("raw.h5ad")

# The newest file format (superblock 3, new-style groups, attribute and
# chunk indexes), as R's hdf5 tools and h5py with libver="latest" write it.
latest = small_adata()
latest.X = sp.csr_matrix(latest.X)
with h5py.File("latest.h5ad", "w", libver="latest") as f:
    ad.io.write_elem(f, "/", latest, dataset_kwargs={"compression": "gzip"})

# Many chunks, with shuffle and checksums, so chunk indexes have more than
# one entry and every filter runs.
big = ad.AnnData(
    X=sp.random(300, 120, density=0.08, format="csr", dtype=np.float32, random_state=7),
    obs=pd.DataFrame(index=[f"cell{i}" for i in range(300)]),
    var=pd.DataFrame(index=[f"gene{i}" for i in range(120)]),
)
big.obs["group"] = pd.Categorical(rng.choice(["a", "b", "c"], size=300))
big.write_h5ad("chunked.h5ad")
with h5py.File("chunked.h5ad", "a") as f:
    for name in ["data", "indices", "indptr"]:
        values = f["X"][name][()]
        del f["X"][name]
        f["X"].create_dataset(
            name, data=values, chunks=(100,), compression="gzip", shuffle=True, fletcher32=True
        )

# anndata before 0.7 (2019) kept obs, var and obsm as compound datasets,
# categories in uns/<column>_categories and raw as raw.X and raw.var, as in
# CELLxGENE's pbmc3k example. Current anndata still reads these.
def legacy(path):
    x = counts(4, 3)
    vlen = h5py.string_dtype()
    obs = np.array(
        [(b"c1", 10, 1.5, 0, "d1"), (b"c2", 20, 2.5, 1, "d2"), (b"c3", 30, 0.25, 0, ""), (b"c4", 40, 4.0, 2, "d1")],
        dtype=[("index", "S2"), ("n_genes", "<i8"), ("pct", "<f4"), ("louvain", "i1"), ("donor", vlen)],
    )
    var = np.array([(b"G1", 5), (b"G2", 6), (b"G3", 7)], dtype=[("index", "S2"), ("n_cells", "<i8")])
    obsm = np.zeros(4, dtype=[("X_pca", "<f4", (3,)), ("X_umap", "<f8", (2,))])
    obsm["X_pca"] = rng.normal(size=(4, 3))
    obsm["X_umap"] = rng.normal(size=(4, 2))
    raw = sp.csr_matrix(counts(4, 5))
    raw_var = np.array([(b"G1",), (b"G2",), (b"G3",), (b"G4",), (b"G5",)], dtype=[("index", "S2")])
    with h5py.File(path, "w") as f:
        f.create_dataset("X", data=x, compression="gzip")
        f.create_dataset("obs", data=obs)
        f.create_dataset("var", data=var)
        f.create_dataset("obsm", data=obsm)
        f.create_dataset("uns/louvain_categories", data=np.array([b"T cells", b"B cells", b"NK"]))
        g = f.create_group("raw.X")
        g.attrs["h5sparse_format"] = "csr"
        g.attrs["h5sparse_shape"] = np.array(raw.shape)
        g.create_dataset("data", data=raw.data)
        g.create_dataset("indices", data=raw.indices)
        g.create_dataset("indptr", data=raw.indptr)
        f.create_dataset("raw.var", data=raw_var)


legacy("legacy.h5ad")

for name in ["dense", "csr_gzip", "csc", "lzf", "raw", "latest", "chunked", "legacy"]:
    expected[f"{name}.h5ad"] = describe(f"{name}.h5ad")


# Cell Ranger 3 and later: one CSC matrix, features by barcodes.
def tenx_v3(path):
    features = GENES + ["CD3_TotalSeqB"]
    ids = [f"ENSG0000000{i}" for i in range(N_GENES)] + ["CD3"]
    types = ["Gene Expression"] * N_GENES + ["Antibody Capture"]
    x = counts(N_CELLS, len(features)).astype(np.int32)
    m = sp.csc_matrix(x.T)  # features by barcodes, column-compressed by barcode
    kw = {"compression": "gzip", "shuffle": True, "chunks": True}
    with h5py.File(path, "w") as f:
        f.attrs["filetype"] = "matrix"
        f.attrs["version"] = 2
        g = f.create_group("matrix")
        g.create_dataset("barcodes", data=np.array(BARCODES, dtype="S"), **kw)
        g.create_dataset("data", data=m.data.astype(np.int32), **kw)
        g.create_dataset("indices", data=m.indices.astype(np.int64), **kw)
        g.create_dataset("indptr", data=m.indptr.astype(np.int64), **kw)
        g.create_dataset("shape", data=np.array(m.shape, dtype=np.int32))
        fg = g.create_group("features")
        fg.create_dataset("_all_tag_keys", data=np.array([b"genome"], dtype="S"))
        fg.create_dataset("id", data=np.array(ids, dtype="S"), **kw)
        fg.create_dataset("name", data=np.array(features, dtype="S"), **kw)
        fg.create_dataset("feature_type", data=np.array(types, dtype="S"), **kw)
        fg.create_dataset("genome", data=np.array(["GRCh38"] * len(features), dtype="S"), **kw)
    return {
        "X": x.astype(np.float64).tolist(),
        "barcodes": BARCODES,
        "id": ids,
        "name": features,
        "feature_type": types,
        "genome": ["GRCh38"] * len(features),
    }


# Cell Ranger 2: one group per genome, genes and gene_names.
def tenx_v2(path):
    ids = [f"ENSG0000000{i}" for i in range(N_GENES)]
    x = counts(N_CELLS, N_GENES).astype(np.int32)
    m = sp.csc_matrix(x.T)
    with h5py.File(path, "w") as f:
        g = f.create_group("GRCh38")
        g.create_dataset("barcodes", data=np.array(BARCODES, dtype="S"))
        g.create_dataset("data", data=m.data.astype(np.int32))
        g.create_dataset("indices", data=m.indices.astype(np.int64))
        g.create_dataset("indptr", data=m.indptr.astype(np.int64))
        g.create_dataset("shape", data=np.array(m.shape, dtype=np.int32))
        g.create_dataset("genes", data=np.array(ids, dtype="S"))
        g.create_dataset("gene_names", data=np.array(GENES, dtype="S"))
    return {
        "X": x.astype(np.float64).tolist(),
        "barcodes": BARCODES,
        "id": ids,
        "name": GENES,
        "genome": ["GRCh38"] * N_GENES,
    }


expected["tenx_v3.h5"] = tenx_v3("tenx_v3.h5")
expected["tenx_v2.h5"] = tenx_v2("tenx_v2.h5")

def none_keys(value, path="$"):
    if isinstance(value, dict):
        for k, v in value.items():
            if not isinstance(k, str):
                print("non-string key at", path, repr(k))
            none_keys(v, f"{path}.{k}")


none_keys(expected)
with open("expected.json", "w") as out:
    json.dump(expected, out, indent=1, sort_keys=True)
    out.write("\n")
print("wrote", ", ".join(sorted(expected)))
