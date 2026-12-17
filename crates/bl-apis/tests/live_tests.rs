//! Checks against the live services. They need the network and the services'
//! goodwill, so they are ignored in the ordinary run:
//!
//!     cargo test -p biolang-apis --test live_tests -- --ignored --test-threads=1
//!
//! Each records an answer a builtin once got wrong.

use bl_apis::{GoClient, NcbiClient, PdbClient, ReactomeClient};

#[test]
#[ignore = "calls NCBI"]
fn ncbi_finds_the_live_myc_gene_only() {
    // 731404 and 729194 are records retired into 4609.
    let found = NcbiClient::new().search_gene("MYC", 10).unwrap();
    assert_eq!(found.ids, ["4609"]);
}

#[test]
#[ignore = "calls Reactome"]
fn reactome_gives_the_pathways_a_gene_is_in() {
    let reactome = ReactomeClient::new();
    let names: Vec<String> = reactome
        .pathways_for_gene("MYC", "Homo sapiens")
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert!(names.iter().any(|n| n == "Signaling by ALK"), "{names:?}");
    // A text search matched "MYC" in "Mycobacterium".
    assert!(
        !names.iter().any(|n| n.contains("Mycobacterium")),
        "{names:?}"
    );
    assert!(!reactome
        .pathways_for_gene("Trp53", "Mus musculus")
        .unwrap()
        .is_empty());
    assert!(reactome
        .pathways_for_gene("NOTAGENE", "Homo sapiens")
        .unwrap()
        .is_empty());
    let error = reactome
        .pathways_for_gene("TP53", "Homo sapien")
        .unwrap_err()
        .to_string();
    assert!(error.contains("Homo sapien"), "{error}");
}

#[test]
#[ignore = "calls UniProt and QuickGO"]
fn go_annotations_take_a_gene_symbol() {
    let annotations = GoClient::new().annotations("TP53", 5).unwrap();
    assert!(!annotations.is_empty());
    assert!(
        annotations
            .iter()
            .all(|a| a.gene_product_id == "UniProtKB:P04637"),
        "{annotations:?}"
    );
}

#[test]
#[ignore = "calls RCSB"]
fn pdb_names_the_organism_of_an_entry_that_starts_with_dna() {
    // 1TUP's first two polymer entities are synthetic DNA; the third is p53.
    let entry = PdbClient::new().entry("1TUP").unwrap();
    assert_eq!(entry.organism, "Homo sapiens");
}
