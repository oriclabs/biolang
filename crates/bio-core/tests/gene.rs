use bio_core::gene::{Genome, QualityOps};

#[test]
fn trim_quality_keeps_the_end_of_the_rightmost_passing_window() {
    // "IIIII#####": the window "III##" (mean 24.8) is the first from the 3'
    // end to reach 20, so seven bases stay.
    let scores = QualityOps::from_ascii("IIIII#####");
    assert_eq!(QualityOps::trim_quality(&scores, 20), 7);
    // Nothing reaches the threshold: the read is trimmed to nothing.
    let all_bad = QualityOps::from_ascii("#####");
    assert_eq!(QualityOps::trim_quality(&all_bad, 20), 0);
    let short_bad = QualityOps::from_ascii("##");
    assert_eq!(QualityOps::trim_quality(&short_bad, 20), 0);
    // A read shorter than the window is judged as one window.
    let short_good = QualityOps::from_ascii("II#");
    assert_eq!(QualityOps::trim_quality(&short_good, 20), 3);
    assert_eq!(QualityOps::trim_quality(&[], 20), 0);
    // A fully good read is kept whole.
    let good = QualityOps::from_ascii("IIIIIIII");
    assert_eq!(QualityOps::trim_quality(&good, 20), 8);
    // A fractional threshold through the general form.
    assert_eq!(QualityOps::trim_quality_window(&[20, 21], 20.5, 5), 2);
    assert_eq!(QualityOps::trim_quality_window(&[20, 20], 20.5, 5), 0);
}

#[test]
fn test_quality_from_ascii() {
    let scores = QualityOps::from_ascii("IIIII");
    assert_eq!(scores, vec![40, 40, 40, 40, 40]);
}

#[test]
fn test_mean_phred() {
    let scores = vec![30, 30, 30, 30];
    assert!((QualityOps::mean_phred(&scores) - 30.0).abs() < 0.01);
}

#[test]
fn test_genome_registry() {
    let g = Genome::from_name("GRCh38").unwrap();
    assert_eq!(g.species, "Homo sapiens");
    assert!(!g.chromosomes.is_empty());
}
