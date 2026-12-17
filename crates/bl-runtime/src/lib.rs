// A slim WASM build leaves builtin groups out of the registry (see the
// builtins-* features), and their code is then unused rather than wrong.
#![cfg_attr(
    not(feature = "full-builtins"),
    allow(dead_code, unused_imports, unused_variables)
)]

// Always available (WASM-safe)
pub mod aliases;
pub mod alignment_files;
pub mod annotation;
mod arguments;
pub mod atac;
pub mod bam_wasm;
pub mod bio_ops;
pub mod bio_plots;
pub mod bio_wasm;
pub mod biostat;
pub mod browser_files;
/// The version of BioLang, for programs that keep or export its results.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod builtins;
pub mod checker;
pub mod chipseq;
pub mod cnv;
pub mod crispr;
pub mod csv;
pub mod datetime;
pub mod deconvolution;
pub mod design;
pub mod dose_response;
pub mod drug;
pub mod env;
pub mod epi;
pub mod excel;
pub mod expression_models;
mod formula;
pub mod genbank;
pub mod glm_fit;
pub mod gpu;
pub mod graph;
pub mod gsea;
pub mod gwas;
pub mod h5ad;
pub mod hash;
pub mod hic;
pub mod hmm;
pub mod host_callback;
pub mod immune;
pub mod inherit;
pub mod interpreter;
pub mod interrupt;
pub mod json;
pub mod longread;
pub mod markdown;
pub mod matrix;
pub mod medcode;
pub mod metabolomics;
pub mod methylation;
pub mod microbiome;
pub mod mixed;
mod mosaic_plot;
pub mod motif;
pub mod mzml;
pub mod network;
mod nls;
pub mod outbreak;
pub mod phylo;
pub mod pipe_trace;
pub mod plot;
pub mod popgen;
mod predictive;
pub mod proteomics;
pub mod pzfx;
pub mod qpcr;
pub mod regex_ops;
pub mod resolve;
pub mod rnaseq;
pub mod sas7bdat;
pub mod search_results;
pub mod seq;
pub mod seq_properties;
pub mod singlecell;
pub mod sparse;
pub mod stat_formats;
pub mod statistics;
pub mod stats;
mod stats_explore;
pub mod stats_extra;
pub mod structure;
pub mod structure_ops;
pub mod table_meta;
pub mod table_ops;
pub mod tempfiles;
mod text_files;
pub mod text_ops;
pub mod tree_ops;
pub mod value_export;
pub mod value_fields;
pub mod variants;
pub mod viz;
pub mod xport;

// Native-only (require filesystem, network, or subprocess)
#[cfg(feature = "apis")]
pub mod apis;

pub mod capabilities;

pub mod policy;

pub mod provenance;

#[cfg(feature = "native")]
pub mod anndata_zarr;
#[cfg(feature = "native")]
pub mod blosc;
#[cfg(feature = "native")]
pub mod container;
#[cfg(feature = "files")]
pub mod enrich;
#[cfg(feature = "files")]
pub mod fs;
#[cfg(feature = "native")]
pub mod http;
#[cfg(feature = "native")]
pub mod interop;
#[cfg(feature = "native")]
pub mod llm;
#[cfg(feature = "native")]
pub mod nf_parse;
#[cfg(feature = "native")]
pub mod notify;
pub mod options;
#[cfg(feature = "native")]
pub mod package;
pub mod package_bundle;
#[cfg(feature = "native")]
pub mod parquet;
#[cfg(feature = "native")]
pub mod plugins;
#[cfg(feature = "native")]
pub mod references;
/// The BioLang Registry: datasets (`bl data`) and packages (`bl install`,
/// `package_update`).
#[cfg(feature = "native")]
pub mod registry;
#[cfg(feature = "native")]
pub mod registry_signature;
#[cfg(feature = "native")]
pub mod sqlite;
#[cfg(feature = "native")]
pub mod transfer;
#[cfg(feature = "files")]
mod tumor;
#[cfg(feature = "native")]
pub mod workspace;

// Bytecode compiler + JIT VM (opt-in)
#[cfg(feature = "bytecode")]
pub mod compiled;

pub use interpreter::Interpreter;
