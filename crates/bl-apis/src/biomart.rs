//! BioMart / Ensembl BioMart client.
//!
//! Attribute queries, gene/SNP lookups.
//! API docs: <https://www.ensembl.org/info/data/biomart/biomart_restful.html>

use serde::{Deserialize, Serialize};

use crate::client::{urlencod, BaseClient};
use crate::config;
use crate::error::Result;

fn base_url() -> String {
    config::resolve_url("biomart", DEFAULT_URL)
}

/// The BioMart endpoint used unless `BIOLANG_BIOMART_URL` or `apis.yaml` says otherwise.
///
/// This is the canonical host, which answers with a 308 to the current archive
/// host; the HTTP client follows it. The regional mirrors (useast, uswest,
/// asia) used to serve the mart directly and avoid that hop, but they no longer
/// complete a TLS handshake, so nothing sent to them gets an answer at all.
pub const DEFAULT_URL: &str = "https://www.ensembl.org/biomart/martservice";

const BIOMART_USER_AGENT: &str = concat!("BioLang/", env!("CARGO_PKG_VERSION"), " curl-compatible");

/// BioMart / Ensembl BioMart client.
pub struct BioMartClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dataset {
    pub name: String,
    #[serde(default)]
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attribute {
    pub name: String,
    #[serde(default)]
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    #[serde(default)]
    pub display_name: String,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl BioMartClient {
    pub fn new() -> Self {
        // BioMart queries regularly take longer than 30s on large Ensembl marts.
        BioMartClient {
            base: BaseClient::with_timeout(std::time::Duration::from_secs(90)),
        }
    }

    pub fn with_client(base: BaseClient) -> Self {
        BioMartClient { base }
    }

    fn get_text(&self, url: &str) -> Result<String> {
        // Ensembl's BioMart gateway currently rejects generic Rust HTTP-client
        // user agents. Identify BioLang while marking this request as compatible
        // with the command-line data-client traffic that the gateway accepts.
        self.base
            .get_text_with_headers(url, &[("User-Agent", BIOMART_USER_AGENT)])
    }

    /// List available datasets.
    pub fn list_datasets(&self) -> Result<Vec<Dataset>> {
        let base = base_url();
        let url = format!("{base}?type=datasets&mart=ENSEMBL_MART_ENSEMBL");
        let text = self.get_text(&url)?;
        let mut datasets = Vec::new();
        for line in text.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 3 && cols[0] == "TableSet" {
                datasets.push(Dataset {
                    name: cols[1].to_string(),
                    display_name: cols[2].to_string(),
                });
            }
        }
        Ok(datasets)
    }

    /// List attributes for a dataset.
    pub fn list_attributes(&self, dataset: &str) -> Result<Vec<Attribute>> {
        let base = base_url();
        let url = format!("{base}?type=attributes&dataset={dataset}");
        let text = self.get_text(&url)?;
        let mut attrs = Vec::new();
        for line in text.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 2 {
                attrs.push(Attribute {
                    name: cols[0].to_string(),
                    display_name: cols[1].to_string(),
                });
            }
        }
        Ok(attrs)
    }

    /// List filters for a dataset.
    pub fn list_filters(&self, dataset: &str) -> Result<Vec<Filter>> {
        let base = base_url();
        let url = format!("{base}?type=filters&dataset={dataset}");
        let text = self.get_text(&url)?;
        let mut filters = Vec::new();
        for line in text.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 2 {
                filters.push(Filter {
                    name: cols[0].to_string(),
                    display_name: cols[1].to_string(),
                });
            }
        }
        Ok(filters)
    }

    /// Execute a BioMart query with specified attributes and filters.
    /// Returns rows of tab-separated values.
    pub fn query(
        &self,
        dataset: &str,
        attributes: &[&str],
        filters: &[(&str, &str)],
    ) -> Result<Vec<Vec<String>>> {
        let xml = build_query_xml(dataset, attributes, filters);
        let base = base_url();
        // BioMart accepts the XML query as a form-encoded query parameter.
        // Passing raw XML happens to work through some redirects but is
        // rejected by the regional endpoints with HTTP 403.
        let url = format!("{base}?query={}", urlencod(&xml));
        let text = self.get_text(&url)?;
        let mut rows = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with("[") {
                continue;
            }
            let cols: Vec<String> = line.split('\t').map(|s| s.to_string()).collect();
            rows.push(cols);
        }
        Ok(rows)
    }

    /// Convenience: query genes by symbol (human dataset).
    pub fn genes_by_symbol(&self, symbols: &[&str]) -> Result<Vec<Vec<String>>> {
        let filter_val = symbols.join(",");
        self.query(
            "hsapiens_gene_ensembl",
            &[
                "ensembl_gene_id",
                "external_gene_name",
                "chromosome_name",
                "start_position",
                "end_position",
                "description",
            ],
            &[("external_gene_name", &filter_val)],
        )
    }

    /// Convenience: query genes by genomic region (human dataset).
    pub fn genes_by_region(&self, chrom: &str, start: u64, end: u64) -> Result<Vec<Vec<String>>> {
        self.query(
            "hsapiens_gene_ensembl",
            &[
                "ensembl_gene_id",
                "external_gene_name",
                "chromosome_name",
                "start_position",
                "end_position",
                "gene_biotype",
            ],
            &[
                ("chromosome_name", chrom),
                ("start", &start.to_string()),
                ("end", &end.to_string()),
            ],
        )
    }
}

impl Default for BioMartClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Build BioMart XML query.
fn build_query_xml(dataset: &str, attributes: &[&str], filters: &[(&str, &str)]) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE Query><Query virtualSchemaName="default" formatter="TSV" header="0" uniqueRows="0" count="" datasetConfigVersion="0.6">"#,
    );
    xml.push_str(&format!(
        r#"<Dataset name="{dataset}" interface="default">"#
    ));
    for (name, value) in filters {
        xml.push_str(&format!(r#"<Filter name="{name}" value="{value}"/>"#));
    }
    for attr in attributes {
        xml.push_str(&format!(r#"<Attribute name="{attr}"/>"#));
    }
    xml.push_str("</Dataset></Query>");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biomart_query_xml_is_safe_for_a_url_query_parameter() {
        let xml = build_query_xml(
            "hsapiens_gene_ensembl",
            &[
                "external_gene_name",
                "mmusculus_homolog_associated_gene_name",
            ],
            &[("external_gene_name", "TP53,BRCA1,KRAS")],
        );
        let encoded = urlencod(&xml);

        assert!(!encoded.contains('<'));
        assert!(!encoded.contains('>'));
        assert!(!encoded.contains(' '));
        assert!(encoded.contains("TP53%2CBRCA1%2CKRAS"));
        assert!(encoded.contains("%3CQuery"));
    }

    // The regional mirrors (useast, uswest, asia) stopped completing a TLS
    // handshake, so every query died with "HandshakeFailure".
    #[test]
    fn default_endpoint_is_the_canonical_host_not_a_regional_mirror() {
        assert_eq!(DEFAULT_URL, "https://www.ensembl.org/biomart/martservice");
    }
}
