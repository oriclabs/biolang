//! GTEx REST API v2 client.
//!
//! API docs: <https://gtexportal.org/api/v2/redoc>

use serde::{Deserialize, Serialize};

use crate::client::BaseClient;
use crate::config;
use crate::error::{ApiError, Result};

/// Pull the result array out of whichever envelope GTEx returns.
///
/// v2 wraps every list in `{data: [...], paging_info: {...}}`, but this client
/// was written against v1, which keyed the array by endpoint name. Reading the
/// old key against the live v2 API silently produced an empty list — the
/// builtin returned nothing rather than failing, so nothing looked wrong.
fn envelope<'a>(response: &'a serde_json::Value, legacy_key: &str) -> &'a serde_json::Value {
    if response["data"].is_array() {
        &response["data"]
    } else {
        &response[legacy_key]
    }
}

fn base_url() -> String {
    config::resolve_url("gtex", "https://gtexportal.org/api/v2")
}

/// The GTEx release every call queries.
const DATASET_ID: &str = "gtex_v8";

pub struct GtexClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct GtexTissue {
    #[serde(rename = "tissueSiteDetailId")]
    pub tissue_id: String,
    #[serde(rename = "tissueSiteDetail")]
    pub tissue_name: String,
    #[serde(rename = "tissueSite")]
    pub tissue_site: String,
    #[serde(rename = "rnaSeqAndGenotypeSampleCount")]
    pub sample_count: u64,
    #[serde(rename = "colorHex")]
    pub color_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TissueExpression {
    /// Gene identifier (Ensembl or symbol depending on query).
    #[serde(rename = "gencodeId")]
    pub gencode_id: String,
    #[serde(rename = "geneSymbol")]
    pub gene_symbol: String,
    #[serde(rename = "tissueSiteDetailId")]
    pub tissue_id: String,
    /// Median TPM across GTEx donors.
    pub median: f64,
    /// Unit (usually "TPM").
    pub unit: String,
    #[serde(rename = "datasetId")]
    pub dataset_id: String,
}

impl Default for TissueExpression {
    fn default() -> Self {
        TissueExpression {
            gencode_id: String::new(),
            gene_symbol: String::new(),
            tissue_id: String::new(),
            median: 0.0,
            unit: String::new(),
            dataset_id: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EqtlRecord {
    #[serde(rename = "gencodeId")]
    pub gencode_id: String,
    #[serde(rename = "geneSymbol")]
    pub gene_symbol: String,
    #[serde(rename = "tissueSiteDetailId")]
    pub tissue_id: String,
    #[serde(rename = "variantId")]
    pub variant_id: String,
    #[serde(rename = "snpId", alias = "rs_id")]
    pub rs_id: String,
    pub pos: u64,
    #[serde(rename = "chromosome", alias = "chr")]
    pub chr: String,
    pub ref_allele: String,
    pub alt_allele: String,
    /// Effect size (beta).
    pub nes: f64,
    /// `None` when GTEx sent none. Never a stand-in number: 1.0 would read as
    /// "not significant".
    #[serde(rename = "pValue", alias = "p_value")]
    pub p_value: Option<f64>,
    /// The single-tissue eQTL endpoint does not report one.
    #[serde(rename = "qValue", alias = "q_value")]
    pub q_value: Option<f64>,
    #[serde(rename = "pValueThreshold")]
    pub p_value_threshold: f64,
}

impl Default for EqtlRecord {
    fn default() -> Self {
        EqtlRecord {
            gencode_id: String::new(),
            gene_symbol: String::new(),
            tissue_id: String::new(),
            variant_id: String::new(),
            rs_id: String::new(),
            pos: 0,
            chr: String::new(),
            ref_allele: String::new(),
            alt_allele: String::new(),
            nes: 0.0,
            p_value: None,
            q_value: None,
            p_value_threshold: 0.05,
        }
    }
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl GtexClient {
    pub fn new() -> Self {
        GtexClient {
            base: BaseClient::new(),
        }
    }

    /// List all GTEx tissues with sample counts.
    pub fn tissues(&self) -> Result<Vec<GtexTissue>> {
        let url = tissues_url(&base_url());
        let resp = self.base.get_json(&url)?;
        Ok(parse_tissues(&resp))
    }

    /// Median TPM expression of a gene across all tissues.
    ///
    /// GTEx indexes expression by versioned GENCODE ID ("ENSG00000141510.16")
    /// and answers anything else with an empty list. A gene symbol or an
    /// unversioned Ensembl ID is looked up first, and a name GTEx does not know
    /// is an error, not an empty result.
    pub fn expression(&self, gene_id: &str) -> Result<Vec<TissueExpression>> {
        let items = self.median_expression(gene_id)?;
        if !items.is_empty() || is_versioned_gencode_id(gene_id) {
            return Ok(items);
        }
        match self.gencode_id(gene_id)? {
            Some(versioned) if versioned != gene_id => self.median_expression(&versioned),
            _ => Err(ApiError::Parse {
                context: "GTEx expression".into(),
                source: format!(
                    "GTEx has no gene '{gene_id}'; give a gene symbol or a GENCODE ID such as ENSG00000141510.16"
                ),
            }),
        }
    }

    fn median_expression(&self, gencode_id: &str) -> Result<Vec<TissueExpression>> {
        let url = format!(
            "{}/expression/medianGeneExpression?gencodeId={}&datasetId={DATASET_ID}",
            base_url(),
            urlencoded(gencode_id)
        );
        let resp = self.base.get_json(&url)?;
        let items = envelope(&resp, "medianGeneExpression")
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        Ok(items)
    }

    /// The versioned GENCODE ID GTEx uses for a gene symbol or Ensembl ID.
    fn gencode_id(&self, gene: &str) -> Result<Option<String>> {
        let url = format!("{}/reference/gene?geneId={}", base_url(), urlencoded(gene));
        let resp = self.base.get_json(&url)?;
        Ok(first_gencode_id(&resp))
    }

    /// Return the top `n` tissues by median TPM for a gene.
    pub fn top_expressed_tissues(
        &self,
        gene_id: &str,
        top_n: usize,
    ) -> Result<Vec<TissueExpression>> {
        let mut expr = self.expression(gene_id)?;
        expr.sort_by(|a, b| {
            b.median
                .partial_cmp(&a.median)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        expr.truncate(top_n);
        Ok(expr)
    }

    /// Significant eQTLs for a gene in a tissue.
    pub fn eqtls(&self, gene_id: &str, tissue: &str) -> Result<Vec<EqtlRecord>> {
        let url = format!(
            "{}/association/singleTissueEqtl?gencodeId={}&tissueSiteDetailId={}&datasetId={DATASET_ID}",
            base_url(),
            urlencoded(gene_id),
            urlencoded(tissue)
        );
        let resp = self.base.get_json(&url)?;
        Ok(parse_eqtls(&resp, "singleTissueEqtl"))
    }

    /// Independent eQTLs (lead variants) for a gene in a tissue.
    pub fn independent_eqtls(&self, gene_id: &str, tissue: &str) -> Result<Vec<EqtlRecord>> {
        let url = format!(
            "{}/association/independentEqtl?gencodeId={}&tissueSiteDetailId={}&datasetId={DATASET_ID}",
            base_url(),
            urlencoded(gene_id),
            urlencoded(tissue)
        );
        let resp = self.base.get_json(&url)?;
        let items = envelope(&resp, "independentEqtl")
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        Ok(items)
    }
}

impl Default for GtexClient {
    fn default() -> Self {
        Self::new()
    }
}

fn tissues_url(base: &str) -> String {
    format!("{base}/dataset/tissueSiteDetail?datasetId={DATASET_ID}")
}

fn parse_tissues(resp: &serde_json::Value) -> Vec<GtexTissue> {
    envelope(resp, "tissueSiteDetail")
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|v| {
            let mut tissue: GtexTissue = serde_json::from_value(v.clone()).ok()?;
            // The flat count was replaced by per-assay summaries. Samples with
            // both RNA-seq and a genotype are the eQTL ones.
            let total = |summary: &str| v[summary]["totalCount"].as_u64();
            if let Some(n) = total("eqtlSampleSummary").or_else(|| total("rnaSeqSampleSummary")) {
                tissue.sample_count = n;
            }
            Some(tissue)
        })
        .collect()
}

fn parse_eqtls(resp: &serde_json::Value, legacy_key: &str) -> Vec<EqtlRecord> {
    envelope(resp, legacy_key)
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect()
}

/// Whether `id` already has the form GTEx indexes by: an Ensembl gene ID
/// with a version.
fn is_versioned_gencode_id(id: &str) -> bool {
    id.starts_with("ENSG") && id.contains('.')
}

/// The GENCODE ID of the first gene in a `/reference/gene` response.
fn first_gencode_id(response: &serde_json::Value) -> Option<String> {
    envelope(response, "gene")[0]["gencodeId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(String::from)
}

fn urlencoded(s: &str) -> String {
    crate::client::percent_encode(s)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_tissue() {
        let json = serde_json::json!({
            "tissueSiteDetailId": "Liver",
            "tissueSiteDetail": "Liver",
            "tissueSite": "Liver",
            "rnaSeqAndGenotypeSampleCount": 208,
            "colorHex": "AABB33"
        });
        let tissue: GtexTissue = serde_json::from_value(json).unwrap();
        assert_eq!(tissue.tissue_id, "Liver");
        assert_eq!(tissue.sample_count, 208);
        assert_eq!(tissue.color_hex, "AABB33");
    }

    #[test]
    fn test_deserialize_tissue_list() {
        let resp = serde_json::json!({
            "tissueSiteDetail": [
                {
                    "tissueSiteDetailId": "Brain_Cortex",
                    "tissueSiteDetail": "Brain - Cortex",
                    "tissueSite": "Brain",
                    "rnaSeqAndGenotypeSampleCount": 205,
                    "colorHex": "C7B8E5"
                },
                {
                    "tissueSiteDetailId": "Whole_Blood",
                    "tissueSiteDetail": "Whole Blood",
                    "tissueSite": "Blood",
                    "rnaSeqAndGenotypeSampleCount": 670,
                    "colorHex": "FF0000"
                }
            ]
        });
        let items: Vec<GtexTissue> = resp["tissueSiteDetail"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].tissue_id, "Brain_Cortex");
        assert_eq!(items[1].tissue_id, "Whole_Blood");
        assert_eq!(items[1].sample_count, 670);
    }

    #[test]
    fn test_deserialize_expression() {
        let resp = serde_json::json!({
            "medianGeneExpression": [
                {
                    "gencodeId": "ENSG00000012048.23",
                    "geneSymbol": "BRCA1",
                    "tissueSiteDetailId": "Breast_Mammary_Tissue",
                    "median": 8.45,
                    "unit": "TPM",
                    "datasetId": "gtex_v8"
                },
                {
                    "gencodeId": "ENSG00000012048.23",
                    "geneSymbol": "BRCA1",
                    "tissueSiteDetailId": "Ovary",
                    "median": 12.3,
                    "unit": "TPM",
                    "datasetId": "gtex_v8"
                }
            ]
        });
        let items: Vec<TissueExpression> = resp["medianGeneExpression"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].gene_symbol, "BRCA1");
        assert!((items[0].median - 8.45).abs() < 1e-9);
        assert_eq!(items[1].tissue_id, "Ovary");
        assert!((items[1].median - 12.3).abs() < 1e-9);
    }

    #[test]
    fn test_top_expressed_tissues_sorts_correctly() {
        let mut records = vec![
            TissueExpression {
                tissue_id: "Liver".into(),
                median: 5.0,
                ..Default::default()
            },
            TissueExpression {
                tissue_id: "Brain_Cortex".into(),
                median: 22.1,
                ..Default::default()
            },
            TissueExpression {
                tissue_id: "Whole_Blood".into(),
                median: 1.2,
                ..Default::default()
            },
            TissueExpression {
                tissue_id: "Lung".into(),
                median: 14.8,
                ..Default::default()
            },
        ];
        records.sort_by(|a, b| {
            b.median
                .partial_cmp(&a.median)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        records.truncate(2);
        assert_eq!(records[0].tissue_id, "Brain_Cortex");
        assert_eq!(records[1].tissue_id, "Lung");
    }

    #[test]
    fn test_deserialize_eqtl() {
        let resp = serde_json::json!({
            "singleTissueEqtl": [
                {
                    "gencodeId": "ENSG00000012048.23",
                    "geneSymbol": "BRCA1",
                    "tissueSiteDetailId": "Breast_Mammary_Tissue",
                    "variantId": "chr17_43092919_G_A_b38",
                    "rs_id": "rs1799966",
                    "pos": 43092919,
                    "chr": "chr17",
                    "ref_allele": "G",
                    "alt_allele": "A",
                    "nes": -0.21,
                    "p_value": 4.5e-8,
                    "q_value": 0.001,
                    "pValueThreshold": 0.05
                }
            ]
        });
        let items: Vec<EqtlRecord> = resp["singleTissueEqtl"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].variant_id, "chr17_43092919_G_A_b38");
        assert_eq!(items[0].rs_id, "rs1799966");
        assert!((items[0].nes - (-0.21)).abs() < 1e-9);
        assert!(items[0].p_value.unwrap() < 1e-7);
        assert_eq!(items[0].chr, "chr17");
    }

    // First row of `/dataset/tissueSiteDetail?datasetId=gtex_v8` as the live
    // API returns it. `rnaSeqAndGenotypeSampleCount` is gone; the same number
    // (samples with both RNA-seq and a genotype) is `eqtlSampleSummary.totalCount`.
    #[test]
    fn test_parse_tissues_live_shape() {
        let resp: serde_json::Value = serde_json::from_str(
            r#"{"data":[{"tissueSiteDetailId":"Adipose_Subcutaneous","colorHex":"FF6600","colorRgb":"255,102,0",
                "datasetId":"gtex_v8","eGeneCount":15607,"expressedGeneCount":28830,"hasEGenes":true,"hasSGenes":true,
                "mappedInHubmap":false,
                "eqtlSampleSummary":{"totalCount":581,"female":{"ageMax":70,"ageMin":21,"ageMean":52.0,"count":194},"male":{"ageMax":70,"ageMin":21,"ageMean":52.4,"count":387}},
                "rnaSeqSampleSummary":{"totalCount":663,"female":{"ageMax":70,"ageMin":21,"ageMean":52.5,"count":218},"male":{"ageMax":70,"ageMin":21,"ageMean":53.0,"count":445}},
                "sGeneCount":5113,"samplingSite":"Subcutaneous tissue beneath the leg's skin sample.",
                "tissueSite":"Adipose Tissue","tissueSiteDetail":"Adipose - Subcutaneous","tissueSiteDetailAbbr":"ADPSBQ",
                "ontologyId":"UBERON:0002190","ontologyIri":"http://purl.obolibrary.org/obo/UBERON_0002190"}],
                "paging_info":{"numberOfPages":1,"page":0,"maxItemsPerPage":250,"totalNumberOfItems":54}}"#,
        )
        .unwrap();
        let tissues = parse_tissues(&resp);
        assert_eq!(tissues.len(), 1);
        assert_eq!(tissues[0].tissue_id, "Adipose_Subcutaneous");
        assert_eq!(tissues[0].tissue_name, "Adipose - Subcutaneous");
        assert_eq!(tissues[0].tissue_site, "Adipose Tissue");
        assert_eq!(tissues[0].sample_count, 581);
    }

    // Left to its default the tissue list is the newest release, while
    // expression and eQTL calls pin a release, so the counts described a
    // different dataset from the one the other calls query.
    #[test]
    fn tissues_come_from_the_same_release_as_expression_and_eqtls() {
        let url = tissues_url("https://gtexportal.org/api/v2");
        assert!(url.ends_with(&format!("datasetId={DATASET_ID}")), "{url}");
    }

    // First rows of `/association/singleTissueEqtl` as the live API returns
    // them: `snpId`, `chromosome`, `pValue`, and no q-value at all.
    #[test]
    fn test_parse_eqtls_live_shape() {
        let resp: serde_json::Value = serde_json::from_str(
            r#"{"data":[{"snpId":"rs1846418","pos":96488647,"snpIdUpper":"RS1846418",
                "variantId":"chr5_96488647_T_G_b38","geneSymbol":"ERAP2","pValue":0.0000901069,
                "geneSymbolUpper":"ERAP2","datasetId":"gtex_v8","tissueSiteDetailId":"Whole_Blood",
                "ontologyId":"UBERON:0013756","chromosome":"chr5","gencodeId":"ENSG00000164308.16","nes":-0.182006},
              {"snpId":"rs143515166","pos":96506318,"snpIdUpper":"RS143515166",
                "variantId":"chr5_96506318_T_TGTTTTA_b38","geneSymbol":"ERAP2",
                "geneSymbolUpper":"ERAP2","datasetId":"gtex_v8","tissueSiteDetailId":"Whole_Blood",
                "ontologyId":"UBERON:0013756","chromosome":"chr5","gencodeId":"ENSG00000164308.16","nes":-0.2}]}"#,
        )
        .unwrap();
        let eqtls = parse_eqtls(&resp, "singleTissueEqtl");
        assert_eq!(eqtls.len(), 2);
        assert_eq!(eqtls[0].rs_id, "rs1846418");
        assert_eq!(eqtls[0].chr, "chr5");
        assert_eq!(eqtls[0].pos, 96488647);
        assert_eq!(eqtls[0].variant_id, "chr5_96488647_T_G_b38");
        assert!((eqtls[0].nes - (-0.182006)).abs() < 1e-9);
        assert_eq!(eqtls[0].p_value, Some(0.0000901069));
        // The second row has had its pValue removed. A missing p-value must
        // read as missing, never as 1.0 ("not significant").
        assert_eq!(eqtls[1].p_value, None);
        assert_eq!(eqtls[0].q_value, None);
    }

    #[test]
    fn test_urlencoded() {
        assert_eq!(urlencoded("ENSG00000012048.23"), "ENSG00000012048.23");
        assert_eq!(urlencoded("Whole Blood"), "Whole%20Blood");
        assert_eq!(urlencoded("C+T"), "C%2BT");
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    #[test]
    fn only_a_versioned_ensembl_id_is_used_as_given() {
        assert!(is_versioned_gencode_id("ENSG00000141510.16"));
        assert!(!is_versioned_gencode_id("ENSG00000141510"));
        assert!(!is_versioned_gencode_id("TP53"));
    }

    #[test]
    fn the_lookup_returns_the_versioned_id() {
        let live = serde_json::json!({ "data": [
            { "geneSymbol": "TP53", "gencodeId": "ENSG00000141510.16" }
        ] });
        assert_eq!(
            first_gencode_id(&live).as_deref(),
            Some("ENSG00000141510.16")
        );
        assert_eq!(first_gencode_id(&serde_json::json!({ "data": [] })), None);
    }
}

#[cfg(test)]
mod encoding_tests {
    use super::*;

    #[test]
    fn every_reserved_character_is_escaped() {
        assert_eq!(urlencoded("a&b#c%d=e?f/g"), "a%26b%23c%25d%3De%3Ff%2Fg");
        assert_eq!(urlencoded("Whole Blood"), "Whole%20Blood");
        assert_eq!(urlencoded("ENSG00000012048.23"), "ENSG00000012048.23");
    }
}
