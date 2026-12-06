//! GEO (Gene Expression Omnibus) client using NCBI E-utilities.
//!
//! No API key required (though NCBI_API_KEY improves rate limits).
//! API docs: <https://www.ncbi.nlm.nih.gov/geo/info/geo_paccess.html>

use crate::client::BaseClient;
use crate::error::{ApiError, Result};

/// The E-utilities base. `api_endpoints()` reports this setting for GEO, and
/// it used to be the only client that ignored it.
fn eutils() -> String {
    crate::config::resolve_url(
        "ncbi_eutils",
        "https://eutils.ncbi.nlm.nih.gov/entrez/eutils",
    )
}

fn esearch_url() -> String {
    format!("{}/esearch.fcgi", eutils().trim_end_matches('/'))
}

fn esummary_url() -> String {
    format!("{}/esummary.fcgi", eutils().trim_end_matches('/'))
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct GeoSeries {
    pub accession: String,
    pub title: String,
    pub summary: String,
    pub organism: String,
    pub n_samples: u64,
    pub platform: String,
    pub pubmed_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GeoSample {
    pub accession: String,
    pub title: String,
    pub source: String,
    pub organism: String,
    pub characteristics: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GeoPlatform {
    pub accession: String,
    pub title: String,
    pub organism: String,
    pub technology: String,
    pub n_samples: u64,
}

// ---------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------

pub struct GeoClient {
    base: BaseClient,
}

impl GeoClient {
    pub fn new() -> Self {
        GeoClient {
            base: BaseClient::new(),
        }
    }

    fn api_key_suffix(&self) -> String {
        if let Some(key) = self.base.get_api_key("NCBI_API_KEY") {
            format!("&api_key={key}")
        } else {
            String::new()
        }
    }

    fn esearch_ids(&self, db: &str, term: &str, max: usize) -> Result<Vec<String>> {
        let url = format!(
            "{}?db={db}&term={}&retmax={max}&retmode=json{}",
            esearch_url(),
            encode(term),
            self.api_key_suffix()
        );
        let json = self.base.get_json(&url)?;
        parse_esearch_ids(&json)
    }

    fn esummary_gds(&self, ids: &[String]) -> Result<Vec<GeoSeries>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let id_str = ids.join(",");
        let url = format!(
            "{}?db=gds&id={id_str}&retmode=json{}",
            esummary_url(),
            self.api_key_suffix()
        );
        let json = self.base.get_json(&url)?;
        parse_gds_summaries(&json)
    }

    /// Search GEO datasets by free-text query.
    pub fn search(&self, query: &str, max: usize) -> Result<Vec<GeoSeries>> {
        let ids = self.esearch_ids("gds", query, max)?;
        self.esummary_gds(&ids)
    }

    /// Fetch a single GEO series by accession (e.g. "GSE12345").
    pub fn series(&self, accession: &str) -> Result<GeoSeries> {
        let term = format!("{accession}[Accession]");
        let ids = self.esearch_ids("gds", &term, 1)?;
        let results = self.esummary_gds(&ids)?;
        results.into_iter().next().ok_or_else(|| ApiError::Parse {
            context: "GEO series".into(),
            source: format!("no series found for {accession}"),
        })
    }

    /// List samples belonging to a GEO series.
    pub fn samples(&self, series_accession: &str, max: usize) -> Result<Vec<GeoSample>> {
        let (db, term) = samples_search(series_accession);
        let ids = self.esearch_ids(db, &term, max)?;
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let id_str = ids.join(",");
        let url = format!(
            "{}?db={db}&id={id_str}&retmode=json{}",
            esummary_url(),
            self.api_key_suffix()
        );
        let json = self.base.get_json(&url)?;
        parse_gsm_summaries(&json)
    }

    /// List GEO platforms for an organism.
    pub fn platforms(&self, organism: &str, max: usize) -> Result<Vec<GeoPlatform>> {
        let term = format!("{organism}[Organism] AND gpl[Entry Type]");
        let ids = self.esearch_ids("gds", &term, max)?;
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let id_str = ids.join(",");
        let url = format!(
            "{}?db=gds&id={id_str}&retmode=json{}",
            esummary_url(),
            self.api_key_suffix()
        );
        let json = self.base.get_json(&url)?;
        parse_gpl_summaries(&json)
    }
}

impl Default for GeoClient {
    fn default() -> Self {
        Self::new()
    }
}

/// The Entrez database and search term that list a series' samples.
///
/// Samples are `gds` records of entry type gsm; Entrez has no "gsm" database.
fn samples_search(series_accession: &str) -> (&'static str, String) {
    (
        "gds",
        format!("{series_accession}[Accession] AND gsm[Entry Type]"),
    )
}

/// The first of `keys` that holds a string. `gds` summaries use lower-case
/// keys (`accession`, `taxon`); the capitalised ones are an older shape.
fn str_field<'a>(entry: &'a serde_json::Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| entry[*k].as_str())
        .unwrap_or_default()
}

fn count_field(entry: &serde_json::Value, key: &str) -> u64 {
    entry[key]
        .as_u64()
        .or_else(|| entry[key].as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Parsers
// ---------------------------------------------------------------------------

fn parse_esearch_ids(json: &serde_json::Value) -> Result<Vec<String>> {
    let result = &json["esearchresult"];
    if let Some(reason) = result["ERROR"].as_str() {
        return Err(ApiError::Parse {
            context: "GEO esearch".into(),
            source: reason.to_string(),
        });
    }
    let ids = result["idlist"]
        .as_array()
        .ok_or_else(|| ApiError::Parse {
            context: "GEO esearch".into(),
            source: "missing idlist".into(),
        })?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    Ok(ids)
}

fn parse_gds_summaries(json: &serde_json::Value) -> Result<Vec<GeoSeries>> {
    let result = json.get("result").ok_or_else(|| ApiError::Parse {
        context: "GEO esummary".into(),
        source: "missing 'result' field".into(),
    })?;

    let uids: Vec<String> = result["uids"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let mut series = Vec::new();
    for uid in &uids {
        let entry = &result[uid.as_str()];
        if entry.is_null() {
            continue;
        }
        let accession = str_field(entry, &["accession", "Accession"]).to_string();
        let pubmed_ids: Vec<String> = entry["pubmedids"]
            .as_array()
            .or_else(|| entry["PubMedIds"].as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| {
                        v.as_str()
                            .map(str::to_string)
                            .or_else(|| v.as_u64().map(|n| n.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        series.push(GeoSeries {
            accession,
            title: entry["title"].as_str().unwrap_or_default().to_string(),
            summary: entry["summary"].as_str().unwrap_or_default().to_string(),
            organism: str_field(entry, &["taxon", "organism"]).to_string(),
            n_samples: count_field(entry, "n_samples"),
            platform: str_field(entry, &["gpl", "GPL"])
                .split(';')
                .filter(|id| !id.is_empty())
                .map(|id| format!("GPL{id}"))
                .collect::<Vec<_>>()
                .join(";"),
            pubmed_ids,
        });
    }
    Ok(series)
}

fn parse_gsm_summaries(json: &serde_json::Value) -> Result<Vec<GeoSample>> {
    let result = json.get("result").ok_or_else(|| ApiError::Parse {
        context: "GEO gsm esummary".into(),
        source: "missing 'result' field".into(),
    })?;

    let uids: Vec<String> = result["uids"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let mut samples = Vec::new();
    for uid in &uids {
        let entry = &result[uid.as_str()];
        if entry.is_null() {
            continue;
        }
        let characteristics: Vec<String> = entry["characteristics_ch1"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_else(|| {
                entry["characteristics_ch1"]
                    .as_str()
                    .map(|s| vec![s.to_string()])
                    .unwrap_or_default()
            });

        // A `gds` sample summary has no per-channel fields: the source is
        // described in `summary` and there are no characteristics.
        samples.push(GeoSample {
            accession: str_field(entry, &["accession", "Accession"]).to_string(),
            title: entry["title"].as_str().unwrap_or_default().to_string(),
            source: str_field(entry, &["source_name_ch1", "summary"]).to_string(),
            organism: str_field(entry, &["organism_ch1", "taxon"]).to_string(),
            characteristics,
        });
    }
    Ok(samples)
}

fn parse_gpl_summaries(json: &serde_json::Value) -> Result<Vec<GeoPlatform>> {
    let result = json.get("result").ok_or_else(|| ApiError::Parse {
        context: "GEO gpl esummary".into(),
        source: "missing 'result' field".into(),
    })?;

    let uids: Vec<String> = result["uids"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let mut platforms = Vec::new();
    for uid in &uids {
        let entry = &result[uid.as_str()];
        if entry.is_null() {
            continue;
        }
        platforms.push(GeoPlatform {
            accession: str_field(entry, &["accession", "Accession"]).to_string(),
            title: entry["title"].as_str().unwrap_or_default().to_string(),
            organism: str_field(entry, &["taxon", "organism"]).to_string(),
            technology: str_field(entry, &["ptechtype", "technology"]).to_string(),
            n_samples: count_field(entry, "n_samples"),
        });
    }
    Ok(platforms)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn gds_summary_json() -> serde_json::Value {
        serde_json::json!({
            "result": {
                "uids": ["200012345"],
                "200012345": {
                    "Accession": "GSE12345",
                    "title": "RNA-seq of human cancer cell lines",
                    "summary": "Transcriptome profiling of 10 cancer cell lines.",
                    "organism": "Homo sapiens",
                    "n_samples": 30,
                    "GPL": "570",
                    "PubMedIds": ["12345678"]
                }
            }
        })
    }

    fn gsm_summary_json() -> serde_json::Value {
        serde_json::json!({
            "result": {
                "uids": ["300001"],
                "300001": {
                    "Accession": "GSM300001",
                    "title": "HeLa cells untreated rep1",
                    "source_name_ch1": "HeLa",
                    "organism_ch1": "Homo sapiens",
                    "characteristics_ch1": ["treatment: none", "passage: 10"]
                }
            }
        })
    }

    fn gpl_summary_json() -> serde_json::Value {
        serde_json::json!({
            "result": {
                "uids": ["570"],
                "570": {
                    "Accession": "GPL570",
                    "title": "Affymetrix Human Genome U133 Plus 2.0 Array",
                    "organism": "Homo sapiens",
                    "technology": "in situ oligonucleotide",
                    "n_samples": 100000
                }
            }
        })
    }

    #[test]
    fn parse_gds_series() {
        let json = gds_summary_json();
        let series = parse_gds_summaries(&json).unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].accession, "GSE12345");
        assert_eq!(series[0].title, "RNA-seq of human cancer cell lines");
        assert_eq!(series[0].n_samples, 30);
        assert_eq!(series[0].platform, "GPL570");
        assert_eq!(series[0].pubmed_ids, vec!["12345678"]);
    }

    #[test]
    fn parse_gsm_samples() {
        let json = gsm_summary_json();
        let samples = parse_gsm_summaries(&json).unwrap();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].accession, "GSM300001");
        assert_eq!(samples[0].source, "HeLa");
        assert_eq!(samples[0].organism, "Homo sapiens");
        assert_eq!(samples[0].characteristics.len(), 2);
        assert_eq!(samples[0].characteristics[0], "treatment: none");
    }

    #[test]
    fn parse_gpl_platforms() {
        let json = gpl_summary_json();
        let platforms = parse_gpl_summaries(&json).unwrap();
        assert_eq!(platforms.len(), 1);
        assert_eq!(platforms[0].accession, "GPL570");
        assert_eq!(platforms[0].technology, "in situ oligonucleotide");
        assert_eq!(platforms[0].n_samples, 100000);
    }

    // The three entry types below are trimmed copies of what
    // `esummary.fcgi?db=gds&retmode=json` returns today: every key is lower
    // case, the organism is `taxon` and the platform technology `ptechtype`.
    fn live_gds_json() -> serde_json::Value {
        serde_json::from_str(
            r#"{"header":{"type":"esummary","version":"0.3"},"result":{
              "uids":["200002553","300048757","100000570"],
              "200002553":{"uid":"200002553","accession":"GSE2553","gds":"","title":"NHGRI_Sarcoma_Baird",
                "summary":"Sarcomas are a biologically complex group of tumors of mesenchymal origin.",
                "gpl":"1977","gse":"2553","taxon":"Homo sapiens","entrytype":"GSE",
                "gdstype":"Expression profiling by array","ptechtype":"","valtype":"","ssinfo":"","subsetinfo":"",
                "pdat":"2005/10/11","suppfile":"",
                "samples":[{"accession":"GSM48846","title":"Patient sample ST248, Liposarcoma"}],
                "relations":[],"extrelations":[],"n_samples":181,"seriestitle":"","platformtitle":"",
                "platformtaxa":"","samplestaxa":"","pubmedids":["16230383"],"projects":[],
                "ftplink":"ftp://ftp.ncbi.nlm.nih.gov/geo/series/GSE2nnn/GSE2553/","geo2r":"yes","bioproject":"PRJNA92161"},
              "300048757":{"uid":"300048757","accession":"GSM48757","gds":"",
                "title":"Patient sample ST390, Malignant Fibrous Histiocytoma",
                "summary":"Malignant Fibrous Histiocytoma (channel 1) Pooled sarcoma cell lines (channel 2)",
                "gpl":"1977","gse":"2553","taxon":"Homo sapiens","entrytype":"GSM","gdstype":"","ptechtype":"",
                "valtype":"","ssinfo":"","subsetinfo":"","pdat":"2005/10/11","suppfile":"","samples":[],
                "relations":[],"extrelations":[],"n_samples":"","seriestitle":"","platformtitle":"",
                "platformtaxa":"","samplestaxa":"","pubmedids":[],"projects":[],"ftplink":"","geo2r":"","bioproject":""},
              "100000570":{"uid":"100000570","accession":"GPL570","gds":"651;1237",
                "title":"[HG-U133_Plus_2] Affymetrix Human Genome U133 Plus 2.0 Array",
                "summary":"Affymetrix submissions are typically submitted to GEO using the GEOarchive method.",
                "gpl":"570","gse":"105416;28476","taxon":"Homo sapiens","entrytype":"GPL","gdstype":"",
                "ptechtype":"in situ oligonucleotide","valtype":"","ssinfo":"","subsetinfo":"",
                "suppfile":"","samples":[],"relations":[],"extrelations":[],"n_samples":177699,"seriestitle":"",
                "platformtitle":"","platformtaxa":"","samplestaxa":"","pubmedids":[],"projects":[],"ftplink":"",
                "geo2r":"","bioproject":""}
            }}"#,
        )
        .unwrap()
    }

    #[test]
    fn parse_gds_series_live_shape() {
        let series = parse_gds_summaries(&live_gds_json()).unwrap();
        let gse = series.iter().find(|s| s.accession == "GSE2553").unwrap();
        assert_eq!(gse.title, "NHGRI_Sarcoma_Baird");
        assert_eq!(gse.organism, "Homo sapiens");
        assert_eq!(gse.platform, "GPL1977");
        assert_eq!(gse.n_samples, 181);
        assert_eq!(gse.pubmed_ids, vec!["16230383"]);
    }

    // A series run on several platforms lists them in one `;`-separated field.
    #[test]
    fn parse_gds_series_on_several_platforms() {
        let mut json = live_gds_json();
        json["result"]["200002553"]["gpl"] = serde_json::json!("570;96");
        let series = parse_gds_summaries(&json).unwrap();
        let gse = series.iter().find(|s| s.accession == "GSE2553").unwrap();
        assert_eq!(gse.platform, "GPL570;GPL96");
    }

    #[test]
    fn parse_gsm_samples_live_shape() {
        let samples = parse_gsm_summaries(&live_gds_json()).unwrap();
        let gsm = samples.iter().find(|s| s.accession == "GSM48757").unwrap();
        assert_eq!(
            gsm.title,
            "Patient sample ST390, Malignant Fibrous Histiocytoma"
        );
        assert_eq!(gsm.organism, "Homo sapiens");
        assert_eq!(
            gsm.source,
            "Malignant Fibrous Histiocytoma (channel 1) Pooled sarcoma cell lines (channel 2)"
        );
    }

    #[test]
    fn parse_gpl_platforms_live_shape() {
        let platforms = parse_gpl_summaries(&live_gds_json()).unwrap();
        let gpl = platforms.iter().find(|p| p.accession == "GPL570").unwrap();
        assert_eq!(gpl.organism, "Homo sapiens");
        assert_eq!(gpl.technology, "in situ oligonucleotide");
        assert_eq!(gpl.n_samples, 177699);
    }

    // There is no Entrez database called "gsm"; samples are `gds` records of
    // entry type gsm.
    #[test]
    fn samples_are_searched_in_the_gds_database() {
        let (db, term) = samples_search("GSE2553");
        assert_eq!(db, "gds");
        assert_eq!(term, "GSE2553[Accession] AND gsm[Entry Type]");
    }

    // What NCBI answers when a search is rejected. It used to surface as
    // "missing idlist", which says nothing about why.
    #[test]
    fn esearch_error_is_reported_as_ncbi_worded_it() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"header":{"type":"esearch","version":"0.3"},"esearchresult":{"ERROR":"Invalid db name specified: gsm"}}"#,
        )
        .unwrap();
        let err = parse_esearch_ids(&json).unwrap_err().to_string();
        assert!(err.contains("Invalid db name specified: gsm"), "{err}");
    }

    #[test]
    fn esearch_ids_are_read_from_the_idlist() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"header":{"type":"esearch","version":"0.3"},"esearchresult":{"count":"181","retmax":"3","retstart":"0","idlist":["300048757","300048756","300048755"],"translationset":[]}}"#,
        )
        .unwrap();
        assert_eq!(
            parse_esearch_ids(&json).unwrap(),
            vec!["300048757", "300048756", "300048755"]
        );
    }

    #[test]
    fn parse_empty_result() {
        let json = serde_json::json!({"result": {"uids": []}});
        let series = parse_gds_summaries(&json).unwrap();
        assert!(series.is_empty());
    }

    #[test]
    fn parse_missing_result_field() {
        let json = serde_json::json!({"something_else": {}});
        assert!(parse_gds_summaries(&json).is_err());
    }

    #[test]
    fn parse_gds_zero_samples() {
        let json = serde_json::json!({
            "result": {
                "uids": ["999"],
                "999": {
                    "Accession": "GSE999",
                    "title": "Empty study",
                    "summary": "",
                    "organism": "Mus musculus",
                    "n_samples": 0,
                    "GPL": "1261",
                    "PubMedIds": []
                }
            }
        });
        let series = parse_gds_summaries(&json).unwrap();
        assert_eq!(series[0].n_samples, 0);
        assert!(series[0].pubmed_ids.is_empty());
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    #[test]
    fn requests_go_to_the_configured_eutils_base() {
        let base = eutils();
        assert_eq!(
            esearch_url(),
            format!("{}/esearch.fcgi", base.trim_end_matches('/'))
        );
        assert_eq!(
            esummary_url(),
            format!("{}/esummary.fcgi", base.trim_end_matches('/'))
        );
    }
}
