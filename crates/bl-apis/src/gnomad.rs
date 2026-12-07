//! gnomAD GraphQL API client.
//!
//! API docs: <https://gnomad.broadinstitute.org/api>

use serde_json;

use crate::client::{service_message, BaseClient};
use crate::config;
use crate::error::{ApiError, Result};

fn base_url() -> String {
    config::resolve_url("gnomad", "https://gnomad.broadinstitute.org/api")
}

pub struct GnomadClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct GnomadVariant {
    pub variant_id: String,
    pub chrom: String,
    pub pos: u64,
    pub ref_allele: String,
    pub alt_allele: String,
    pub af: f64,
    pub ac: u64,
    pub an: u64,
    pub n_homozygotes: u64,
    pub consequence: String,
    pub lof: String,
    pub gene: String,
    pub dataset: String,
}

#[derive(Debug, Clone)]
pub struct GnomadGeneResult {
    pub gene_id: String,
    pub gene_name: String,
    pub variants: Vec<GnomadVariant>,
}

#[derive(Debug, Clone)]
pub struct PopulationFreq {
    pub population: String,
    pub af: f64,
    pub ac: u64,
    pub an: u64,
    pub n_homozygotes: u64,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

/// "Not found", unless gnomAD said why there is no answer (a GraphQL error
/// such as a renamed field or an unknown dataset), which is more useful.
fn not_found(resp: &serde_json::Value, otherwise: &str) -> String {
    match service_message(resp) {
        Some(said) => format!("{otherwise}; gnomAD said: {said}"),
        None => otherwise.to_string(),
    }
}

impl GnomadClient {
    pub fn new() -> Self {
        GnomadClient {
            base: BaseClient::new(),
        }
    }

    fn query(&self, query: &str, variables: serde_json::Value) -> Result<serde_json::Value> {
        let url = base_url();
        let body = serde_json::json!({ "query": query, "variables": variables });
        self.base.post_json(&url, &body)
    }

    /// Fetch a single variant by ID (e.g. "1-55516888-G-GA").
    pub fn variant(&self, variant_id: &str, dataset: &str) -> Result<GnomadVariant> {
        let vars = serde_json::json!({
            "variantId": variant_id,
            "datasetId": dataset
        });
        let resp = self.query(VARIANT_QUERY, vars)?;
        let v = &resp["data"]["variant"];
        if v.is_null() {
            return Err(ApiError::Parse {
                context: "gnomAD variant".into(),
                source: not_found(
                    &resp,
                    &format!("variant {variant_id} not found in dataset {dataset}"),
                ),
            });
        }
        Ok(parse_variant(v, "", dataset))
    }

    /// Fetch all variants in a gene.
    pub fn gene_variants(&self, gene_symbol: &str, dataset: &str) -> Result<GnomadGeneResult> {
        let q = r#"
            query GeneVariants($geneSymbol: String!, $datasetId: DatasetId!) {
              gene(gene_symbol: $geneSymbol, reference_genome: GRCh38) {
                # gnomAD renamed this: the Gene type now exposes `symbol`,
                # and asking for `gene_name` fails the whole query with a 400.
                gene_id symbol
                variants(dataset: $datasetId) {
                  variantId chrom pos ref alt
                  exome { ac an af homozygote_count }
                  genome { ac an af homozygote_count }
                  consequence lof
                }
              }
            }
        "#;
        let vars = serde_json::json!({
            "geneSymbol": gene_symbol,
            "datasetId": dataset
        });
        let resp = self.query(q, vars)?;
        let gene = &resp["data"]["gene"];
        if gene.is_null() {
            return Err(ApiError::Parse {
                context: "gnomAD gene".into(),
                source: not_found(&resp, &format!("gene {gene_symbol} not found")),
            });
        }
        let gene_id = gene["gene_id"].as_str().unwrap_or("").to_string();
        let gene_name = gene["symbol"].as_str().unwrap_or(gene_symbol).to_string();
        let variants = gene["variants"]
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .map(|v| parse_variant(v, &gene_name, dataset))
            .collect();
        Ok(GnomadGeneResult {
            gene_id,
            gene_name,
            variants,
        })
    }

    /// Fetch population-level allele frequencies for a variant.
    pub fn variant_populations(
        &self,
        variant_id: &str,
        dataset: &str,
    ) -> Result<Vec<PopulationFreq>> {
        let q = r#"
            query VariantPops($variantId: String!, $datasetId: DatasetId!) {
              variant(variantId: $variantId, dataset: $datasetId) {
                genome {
                  populations { id ac an homozygote_count }
                }
                exome {
                  populations { id ac an homozygote_count }
                }
              }
            }
        "#;
        let vars = serde_json::json!({
            "variantId": variant_id,
            "datasetId": dataset
        });
        let resp = self.query(q, vars)?;
        let v = &resp["data"]["variant"];
        if v.is_null() {
            return Ok(vec![]);
        }
        // prefer genome populations, fall back to exome
        let pops_json = if !v["genome"]["populations"].is_null() {
            &v["genome"]["populations"]
        } else {
            &v["exome"]["populations"]
        };
        let pops = pops_json
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .map(|p| {
                let ac = p["ac"].as_u64().unwrap_or(0);
                let an = p["an"].as_u64().unwrap_or(0);
                PopulationFreq {
                    population: p["id"].as_str().unwrap_or("").to_string(),
                    // A population no longer carries `af`, so derive it. Leaving
                    // the old field in the query failed the whole request.
                    af: if an > 0 { ac as f64 / an as f64 } else { 0.0 },
                    ac,
                    an,
                    n_homozygotes: p["homozygote_count"].as_u64().unwrap_or(0),
                }
            })
            .collect();
        Ok(pops)
    }
}

impl Default for GnomadClient {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const VARIANT_QUERY: &str = r#"
    query Variant($variantId: String!, $datasetId: DatasetId!) {
      variant(variantId: $variantId, dataset: $datasetId) {
        variantId chrom pos ref alt
        exome { ac an af homozygote_count }
        genome { ac an af homozygote_count }
        transcript_consequences { canonical major_consequence lof gene_symbol }
      }
    }
"#;

/// Consequence and LoF call of a variant.
///
/// A variant listed under a gene carries them directly; a single variant
/// carries one row per transcript instead, where the canonical transcript's row
/// is the one the gene-level value corresponds to.
fn consequence_and_lof(v: &serde_json::Value) -> (String, String) {
    let rows = v["transcript_consequences"].as_array();
    let row = rows.and_then(|rows| {
        rows.iter()
            .find(|r| r["canonical"].as_bool() == Some(true))
            .or_else(|| rows.first())
    });
    let pick = |direct: &str, per_transcript: &str| {
        v[direct]
            .as_str()
            .or_else(|| row.and_then(|r| r[per_transcript].as_str()))
            .unwrap_or("")
            .to_string()
    };
    (pick("consequence", "major_consequence"), pick("lof", "lof"))
}

fn parse_variant(v: &serde_json::Value, gene: &str, dataset: &str) -> GnomadVariant {
    // Prefer exome counts; fall back to genome
    let (ac, an, af, hom) = {
        let exome = &v["exome"];
        let genome = &v["genome"];
        // Exome counts when the variant was seen there, else genome counts,
        // else the exome's own zero: a variant called in exomes only and
        // filtered to no carriers still has the number of alleles examined,
        // and reading the absent genome side reported that as 0 too.
        let src = if !exome.is_null() && exome["ac"].as_u64().unwrap_or(0) > 0 {
            exome
        } else if !genome.is_null() {
            genome
        } else {
            exome
        };
        (
            src["ac"].as_u64().unwrap_or(0),
            src["an"].as_u64().unwrap_or(0),
            src["af"].as_f64().unwrap_or(0.0),
            src["homozygote_count"].as_u64().unwrap_or(0),
        )
    };
    let (consequence, lof) = consequence_and_lof(v);
    GnomadVariant {
        variant_id: v["variantId"].as_str().unwrap_or("").to_string(),
        chrom: v["chrom"].as_str().unwrap_or("").to_string(),
        pos: v["pos"].as_u64().unwrap_or(0),
        ref_allele: v["ref"].as_str().unwrap_or("").to_string(),
        alt_allele: v["alt"].as_str().unwrap_or("").to_string(),
        af,
        ac,
        an,
        n_homozygotes: hom,
        consequence,
        lof,
        gene: if gene.is_empty() {
            gene_symbol(v)
        } else {
            gene.to_string()
        },
        dataset: dataset.to_string(),
    }
}

/// The gene a single variant falls in: the canonical transcript's, or the
/// first listed. A variant fetched by ID is not fetched through a gene, so
/// nothing else names it.
fn gene_symbol(v: &serde_json::Value) -> String {
    let rows = v["transcript_consequences"].as_array();
    rows.and_then(|rows| {
        rows.iter()
            .find(|r| r["canonical"].as_bool() == Some(true))
            .or_else(|| rows.first())
    })
    .and_then(|row| row["gene_symbol"].as_str())
    .unwrap_or("")
    .to_string()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_found_quotes_what_gnomad_said() {
        let answer = serde_json::json!({
            "errors": [{"message": "Unknown dataset: gnomad_r9"}],
            "data": {"variant": null}
        });
        let said = not_found(&answer, "variant 1-55516888-G-GA not found");
        assert!(said.contains("Unknown dataset: gnomad_r9"), "{said}");
        let plain = not_found(&serde_json::json!({"data": {"variant": null}}), "not found");
        assert_eq!(plain, "not found");
    }

    fn mock_variant_json() -> serde_json::Value {
        serde_json::json!({
            "variantId": "1-55516888-G-GA",
            "chrom": "1",
            "pos": 55516888u64,
            "ref": "G",
            "alt": "GA",
            "exome": { "ac": 12, "an": 240000, "af": 0.00005, "homozygote_count": 0 },
            "genome": { "ac": 3, "an": 60000, "af": 0.00005, "homozygote_count": 0 },
            "consequence": "frameshift_variant",
            "lof": "HC"
        })
    }

    #[test]
    fn test_parse_variant_prefers_exome() {
        let v = mock_variant_json();
        let parsed = parse_variant(&v, "PCSK9", "gnomad_r4");
        assert_eq!(parsed.variant_id, "1-55516888-G-GA");
        assert_eq!(parsed.chrom, "1");
        assert_eq!(parsed.pos, 55516888);
        assert_eq!(parsed.ref_allele, "G");
        assert_eq!(parsed.alt_allele, "GA");
        assert_eq!(parsed.ac, 12); // exome preferred
        assert_eq!(parsed.an, 240000);
        assert_eq!(parsed.consequence, "frameshift_variant");
        assert_eq!(parsed.lof, "HC");
        assert_eq!(parsed.gene, "PCSK9");
        assert_eq!(parsed.dataset, "gnomad_r4");
    }

    // A single variant comes back as `VariantDetails`, which has no
    // `consequence` or `lof`: asking for them fails the whole query (HTTP 400).
    #[test]
    fn variant_query_asks_only_for_fields_a_single_variant_has() {
        assert!(VARIANT_QUERY.contains("transcript_consequences {"));
        let outside_the_block = VARIANT_QUERY
            .lines()
            .filter(|l| !l.contains("transcript_consequences"))
            .collect::<String>();
        assert!(!outside_the_block.contains("consequence"));
        assert!(!outside_the_block.contains("lof"));
    }

    // 1-55051215-G-GA in gnomad_r4, as the live API returns it.
    #[test]
    fn test_parse_variant_details_live_shape() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"variantId":"1-55051215-G-GA","chrom":"1","pos":55051215,"ref":"G","alt":"GA",
                "exome":{"ac":192,"an":303936,"af":0.0006317119393556538,"homozygote_count":2},
                "genome":{"ac":727,"an":152324,"af":0.004772721304587589,"homozygote_count":9},
                "transcript_consequences":[
                  {"major_consequence":"intron_variant","lof":null,"gene_symbol":"PCSK9","canonical":true},
                  {"major_consequence":"intron_variant","lof":null,"gene_symbol":"PCSK9","canonical":null},
                  {"major_consequence":"non_coding_transcript_exon_variant","lof":null,"gene_symbol":"PCSK9","canonical":null}
                ]}"#,
        )
        .unwrap();
        let parsed = parse_variant(&v, "", "gnomad_r4");
        assert_eq!(parsed.variant_id, "1-55051215-G-GA");
        assert_eq!(parsed.ac, 192);
        assert_eq!(parsed.consequence, "intron_variant");
        assert_eq!(parsed.lof, "");
    }

    // Same shape, canonical transcript listed second.
    #[test]
    fn test_parse_variant_details_takes_the_canonical_transcript() {
        let v = serde_json::json!({
            "variantId": "1-55039974-G-T", "chrom": "1", "pos": 55039974u64, "ref": "G", "alt": "T",
            "exome": { "ac": 3, "an": 1400000, "af": 0.000002, "homozygote_count": 0 },
            "genome": serde_json::Value::Null,
            "transcript_consequences": [
                { "major_consequence": "non_coding_transcript_exon_variant", "lof": null, "gene_symbol": "PCSK9", "canonical": null },
                { "major_consequence": "stop_gained", "lof": "HC", "gene_symbol": "PCSK9", "canonical": true }
            ]
        });
        let parsed = parse_variant(&v, "", "gnomad_r4");
        assert_eq!(parsed.consequence, "stop_gained");
        assert_eq!(parsed.lof, "HC");
    }

    #[test]
    fn test_parse_variant_falls_back_to_genome() {
        let v = serde_json::json!({
            "variantId": "17-43092919-G-A",
            "chrom": "17",
            "pos": 43092919u64,
            "ref": "G",
            "alt": "A",
            "exome": serde_json::Value::Null,
            "genome": { "ac": 45, "an": 125748, "af": 0.000358, "homozygote_count": 1 },
            "consequence": "missense_variant",
            "lof": ""
        });
        let parsed = parse_variant(&v, "BRCA1", "gnomad_r4");
        assert_eq!(parsed.ac, 45);
        assert_eq!(parsed.an, 125748);
        assert!((parsed.af - 0.000358).abs() < 1e-9);
        assert_eq!(parsed.n_homozygotes, 1);
        assert_eq!(parsed.consequence, "missense_variant");
    }

    #[test]
    fn test_parse_variant_missing_fields() {
        let v = serde_json::json!({
            "variantId": "2-100-A-T",
            "chrom": "2",
            "pos": 100u64,
            "ref": "A",
            "alt": "T",
            "exome": serde_json::Value::Null,
            "genome": serde_json::Value::Null,
            "consequence": serde_json::Value::Null,
            "lof": serde_json::Value::Null
        });
        let parsed = parse_variant(&v, "", "gnomad_r4");
        assert_eq!(parsed.ac, 0);
        assert_eq!(parsed.an, 0);
        assert_eq!(parsed.af, 0.0);
        assert_eq!(parsed.consequence, "");
        assert_eq!(parsed.lof, "");
    }

    #[test]
    fn test_parse_populations() {
        let pops_json = serde_json::json!([
            { "id": "afr", "ac": 8, "an": 30000, "af": 0.000267, "homozygote_count": 0 },
            { "id": "eur", "ac": 4, "an": 90000, "af": 0.0000444, "homozygote_count": 0 },
            { "id": "sas", "ac": 0, "an": 15000, "af": 0.0, "homozygote_count": 0 }
        ]);
        let pops: Vec<PopulationFreq> = pops_json
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                let ac = p["ac"].as_u64().unwrap_or(0);
                let an = p["an"].as_u64().unwrap_or(0);
                PopulationFreq {
                    population: p["id"].as_str().unwrap_or("").to_string(),
                    // A population no longer carries `af`, so derive it. Leaving
                    // the old field in the query failed the whole request.
                    af: if an > 0 { ac as f64 / an as f64 } else { 0.0 },
                    ac,
                    an,
                    n_homozygotes: p["homozygote_count"].as_u64().unwrap_or(0),
                }
            })
            .collect();
        assert_eq!(pops.len(), 3);
        assert_eq!(pops[0].population, "afr");
        assert_eq!(pops[0].ac, 8);
        assert_eq!(pops[1].population, "eur");
        assert_eq!(pops[2].an, 15000);
        assert_eq!(pops[2].ac, 0);
    }

    #[test]
    fn test_parse_gene_result() {
        let resp = serde_json::json!({
            "data": {
                "gene": {
                    "gene_id": "ENSG00000169174",
                    "gene_name": "PCSK9",
                    "variants": [
                        {
                            "variantId": "1-55516888-G-GA",
                            "chrom": "1", "pos": 55516888u64, "ref": "G", "alt": "GA",
                            "exome": { "ac": 12, "an": 240000, "af": 0.00005, "homozygote_count": 0 },
                            "genome": serde_json::Value::Null,
                            "consequence": "frameshift_variant", "lof": "HC"
                        },
                        {
                            "variantId": "1-55524276-C-T",
                            "chrom": "1", "pos": 55524276u64, "ref": "C", "alt": "T",
                            "exome": { "ac": 1, "an": 240000, "af": 0.0000042, "homozygote_count": 0 },
                            "genome": serde_json::Value::Null,
                            "consequence": "stop_gained", "lof": "HC"
                        }
                    ]
                }
            }
        });
        let gene = &resp["data"]["gene"];
        let gene_id = gene["gene_id"].as_str().unwrap_or("").to_string();
        let gene_name = gene["gene_name"].as_str().unwrap_or("").to_string();
        let variants: Vec<GnomadVariant> = gene["variants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| parse_variant(v, &gene_name, "gnomad_r4"))
            .collect();
        assert_eq!(gene_id, "ENSG00000169174");
        assert_eq!(gene_name, "PCSK9");
        assert_eq!(variants.len(), 2);
        assert_eq!(variants[0].lof, "HC");
        assert_eq!(variants[1].consequence, "stop_gained");
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    #[test]
    fn an_exome_only_variant_with_no_carriers_keeps_its_allele_number() {
        let v = serde_json::json!({
            "variantId": "1-55039774-C-T", "chrom": "1", "pos": 55039774, "ref": "C", "alt": "T",
            "exome": { "ac": 0, "an": 1461870, "af": 0.0, "homozygote_count": 0 },
            "genome": null
        });
        let parsed = parse_variant(&v, "PCSK9", "gnomad_r4");
        assert_eq!(parsed.ac, 0);
        assert_eq!(parsed.an, 1461870);
    }

    #[test]
    fn genome_counts_are_used_when_the_exome_saw_no_carrier() {
        let v = serde_json::json!({
            "variantId": "1-1-A-T",
            "exome": { "ac": 0, "an": 1000, "af": 0.0, "homozygote_count": 0 },
            "genome": { "ac": 4, "an": 152000, "af": 0.000026, "homozygote_count": 0 }
        });
        let parsed = parse_variant(&v, "PCSK9", "gnomad_r4");
        assert_eq!((parsed.ac, parsed.an), (4, 152000));
    }

    #[test]
    fn a_variant_fetched_by_id_names_its_gene() {
        assert!(VARIANT_QUERY.contains("gene_symbol"));
        let v = serde_json::json!({
            "variantId": "1-55051215-G-GA",
            "exome": { "ac": 192, "an": 303936, "af": 0.00063, "homozygote_count": 2 },
            "genome": null,
            "transcript_consequences": [
                { "major_consequence": "intron_variant", "lof": null, "gene_symbol": "OTHER", "canonical": null },
                { "major_consequence": "intron_variant", "lof": null, "gene_symbol": "PCSK9", "canonical": true }
            ]
        });
        assert_eq!(parse_variant(&v, "", "gnomad_r4").gene, "PCSK9");
        // Fetched through a gene, the gene asked for is kept.
        assert_eq!(parse_variant(&v, "ASKED", "gnomad_r4").gene, "ASKED");
    }
}
