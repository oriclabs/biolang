//! Typed bioinformatics API clients.
//!
//! Blocking HTTP via `ureq` — suitable for direct use or wrapping
//! in `spawn_blocking` for async contexts. In WebAssembly the program around
//! the module sends the requests instead.

#[cfg(target_arch = "wasm32")]
pub mod around;
// WebAssembly keeps answers in memory and leaves the files' part unused.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub mod cache;
pub mod client;
pub mod config;
pub mod error;
#[cfg(not(target_arch = "wasm32"))]
pub mod net;
mod variable;

pub mod biocontainers;
pub mod biomart;
pub mod cbioportal;
pub mod clinvar;
pub mod cosmic;
pub mod ensembl;
pub mod galaxy;
pub mod geo;
pub mod gnomad;
pub mod go;
pub mod gtex;
pub mod kegg;
pub mod ncbi;
pub mod ncbi_datasets;
pub mod nfcore;
pub mod opentargets;
pub mod pdb;
pub mod reactome;
pub mod string_db;
pub mod ucsc;
pub mod uniprot;

pub use biocontainers::BioContainersClient;
pub use biomart::BioMartClient;
pub use cbioportal::CbioPortalClient;
pub use client::{describe_age, stale_uses_so_far, take_stale_uses, BaseClient, StaleUse};
pub use clinvar::ClinVarClient;
pub use cosmic::CosmicClient;
pub use ensembl::EnsemblClient;
pub use error::{ApiError, Result};
pub use galaxy::GalaxyToolShedClient;
pub use geo::GeoClient;
pub use gnomad::GnomadClient;
pub use go::GoClient;
pub use gtex::GtexClient;
pub use kegg::KeggClient;
pub use ncbi::NcbiClient;
pub use ncbi_datasets::NcbiDatasetsClient;
pub use nfcore::NfCoreClient;
pub use opentargets::OpenTargetsClient;
pub use pdb::PdbClient;
pub use reactome::ReactomeClient;
pub use string_db::StringDbClient;
pub use ucsc::UcscClient;
pub use uniprot::UniProtClient;
