use bl_core::sparse_matrix::SparseMatrix;
use bl_core::value::RecordMap;
use bl_core::value::{Table, Value};
use bl_runtime::stats::call_stats_builtin;

fn numbers(values: &[f64]) -> Value {
    Value::List(
        values
            .iter()
            .copied()
            .map(Value::Float)
            .collect::<Vec<_>>()
            .into(),
    )
}

fn strings(values: &[&str]) -> Value {
    Value::List(
        values
            .iter()
            .map(|value| Value::Str((*value).into()))
            .collect::<Vec<_>>()
            .into(),
    )
}

fn numeric_table(columns: &[(&str, &[f64])]) -> Value {
    let names = columns.iter().map(|(name, _)| (*name).into()).collect();
    let row_count = columns.first().map(|(_, values)| values.len()).unwrap_or(0);
    let rows = (0..row_count)
        .map(|row| {
            columns
                .iter()
                .map(|(_, values)| Value::Float(values[row]))
                .collect()
        })
        .collect();
    Value::Table(Table::new(names, rows))
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Record(record) = value else {
        panic!("expected Record, got {value:?}");
    };
    record
        .get(name)
        .unwrap_or_else(|| panic!("missing field {name}"))
}

fn float_field(value: &Value, name: &str) -> f64 {
    match field(value, name) {
        Value::Float(value) => *value,
        Value::Int(value) => *value as f64,
        other => panic!("expected numeric field {name}, got {other:?}"),
    }
}

#[test]
fn numeric_exploration_reports_full_data_provenance_and_robust_choice() {
    let input = Value::List(
        vec![
            Value::Float(12.1),
            Value::Float(12.4),
            Value::Nil,
            Value::Float(12.8),
            Value::Float(13.0),
            Value::Float(13.2),
            Value::Float(13.5),
            Value::Float(29.0),
            Value::Float(f64::NAN),
        ]
        .into(),
    );
    let report = call_stats_builtin("stats_explore", vec![input]).unwrap();
    let data = field(&report, "data");
    assert_eq!(field(data, "received"), &Value::Int(9));
    assert_eq!(field(data, "used"), &Value::Int(7));
    assert_eq!(field(data, "missing"), &Value::Int(1));
    assert_eq!(field(data, "non_finite"), &Value::Int(1));

    let suggestion = field(&report, "suggestion");
    assert_eq!(field(suggestion, "center"), &Value::Str("median".into()));
    assert_eq!(field(suggestion, "spread"), &Value::Str("IQR".into()));

    let Value::List(outliers) = field(&report, "outliers") else {
        panic!("outliers should be a List");
    };
    assert_eq!(outliers.len(), 1);
    assert_eq!(field(&outliers[0], "index"), &Value::Int(7));
}

#[test]
fn numeric_exploration_uses_sample_variance_and_type_seven_quantiles() {
    let report = call_stats_builtin("stats_explore", vec![numbers(&[1.0, 2.0, 3.0, 4.0])]).unwrap();
    let summary = field(&report, "summary");
    assert!((float_field(summary, "mean") - 2.5).abs() < 1e-12);
    assert!((float_field(summary, "variance") - 1.666_666_666_666_666_7).abs() < 1e-12);
    assert!((float_field(summary, "q1") - 1.75).abs() < 1e-12);
    assert!((float_field(summary, "q3") - 3.25).abs() < 1e-12);
}

#[test]
fn numeric_exploration_explains_observed_sd_bands_without_calling_them_outliers() {
    let report = call_stats_builtin(
        "stats_explore",
        vec![numbers(&[-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0])],
    )
    .unwrap();
    let visual = field(&report, "visual_guide");
    let Value::List(bands) = field(visual, "sd_bands") else {
        panic!("sd_bands should be a List");
    };
    assert_eq!(bands.len(), 3);
    assert_eq!(field(&bands[0], "multiple"), &Value::Int(1));
    assert!((float_field(&bands[0], "observed_proportion") - 5.0 / 7.0).abs() < 1e-12);
    assert!((float_field(&bands[0], "normal_reference_proportion") - 0.6827).abs() < 1e-12);
    assert!(
        matches!(field(visual, "sd_band_caution"), Value::Str(value) if value.contains("not automatically"))
    );
    assert!(matches!(field(visual, "reading_order"), Value::List(items) if items.len() == 6));
    assert!(
        matches!(field(visual, "ascii"), Value::Str(value) if value.contains("95%") && value.contains("not an outlier test"))
    );
}

#[test]
fn grouped_exploration_preserves_first_seen_group_order() {
    let report = call_stats_builtin(
        "stats_compare",
        vec![
            numbers(&[4.0, 5.0, 8.0, 9.0]),
            strings(&["B", "A", "B", "A"]),
        ],
    )
    .unwrap();
    let Value::List(names) = field(&report, "group_names") else {
        panic!("group_names should be List");
    };
    assert_eq!(names[0], Value::Str("B".into()));
    assert_eq!(names[1], Value::Str("A".into()));
}

#[test]
fn grouped_exploration_recommends_explicit_welch_and_reports_spread_clue() {
    let report = call_stats_builtin(
        "stats_compare",
        vec![
            numbers(&[1.0, 2.0, 3.0, 1.0, 10.0, 20.0]),
            strings(&["A", "A", "A", "B", "B", "B"]),
        ],
    )
    .unwrap();
    assert_eq!(
        field(&report, "recommended_test"),
        &Value::Str("welch_t".into())
    );
    assert!(matches!(
        field(&report, "recommended_call"),
        Value::Str(value) if value.contains("variance: \"welch\"")
    ));
    assert_eq!(field(&report, "unequal_spread_clue"), &Value::Bool(true));
    assert!(float_field(&report, "variance_ratio") > 10.0);
}

#[test]
fn multi_group_exploration_recommends_welch_anova_and_compares_all_spreads() {
    let report = call_stats_builtin(
        "stats_compare",
        vec![
            numbers(&[1.0, 2.0, 3.0, 1.0, 8.0, 16.0, 4.0, 5.0, 6.0]),
            strings(&["A", "A", "A", "B", "B", "B", "C", "C", "C"]),
        ],
    )
    .unwrap();
    assert_eq!(
        field(&report, "recommended_test"),
        &Value::Str("welch_anova".into())
    );
    assert_eq!(
        field(&report, "recommended_call"),
        &Value::Str("anova(groups, {variance: \"welch\"})".into())
    );
    assert_eq!(field(&report, "unequal_spread_clue"), &Value::Bool(true));
    assert!(float_field(&report, "variance_ratio") > 50.0);
}

#[test]
fn relationship_uses_pairwise_complete_observations() {
    let x = Value::List(vec![Value::Int(1), Value::Nil, Value::Int(3), Value::Int(4)].into());
    let y = Value::List(vec![Value::Int(2), Value::Int(999), Value::Int(6), Value::Int(8)].into());
    let report = call_stats_builtin("stats_relationship", vec![x, y]).unwrap();
    assert_eq!(field(&report, "complete_pairs"), &Value::Int(3));
    assert_eq!(field(&report, "excluded_pairs"), &Value::Int(1));
    assert!((float_field(&report, "pearson") - 1.0).abs() < 1e-12);
    assert!((float_field(&report, "spearman") - 1.0).abs() < 1e-12);
}

#[test]
fn categorical_exploration_reports_tied_modes() {
    let report = call_stats_builtin(
        "stats_categories",
        vec![strings(&[
            "treated", "control", "treated", "control", "unknown",
        ])],
    )
    .unwrap();
    assert_eq!(field(&report, "n_levels"), &Value::Int(3));
    let Value::List(modes) = field(&report, "modes") else {
        panic!("modes should be List");
    };
    assert_eq!(modes.len(), 2);
    assert_eq!(modes[0], Value::Str("treated".into()));
    assert_eq!(modes[1], Value::Str("control".into()));
}

#[test]
fn distribution_plot_discloses_visual_sampling_but_uses_full_histogram() {
    let values = (0..100).map(|value| Value::Int(value)).collect::<Vec<_>>();
    let options = Value::Record(RecordMap::from([("max_points".to_string(), Value::Int(10))]).into());
    let plot = call_stats_builtin(
        "stats_distribution_plot",
        vec![Value::List(values.into()), options],
    )
    .unwrap();
    let Value::Str(svg) = plot else {
        panic!("plot should be SVG String");
    };
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("Dots show every 10th observation"));
    assert!(svg.contains("calculations and histogram use all finite values"));
}

#[test]
fn distribution_ascii_is_annotated_and_discloses_exclusions() {
    let input = Value::List(
        vec![
            Value::Int(1),
            Value::Int(2),
            Value::Int(3),
            Value::Int(4),
            Value::Int(20),
            Value::Nil,
        ]
        .into(),
    );
    let chart = call_stats_builtin("stats_distribution_ascii", vec![input]).unwrap();
    let Value::Str(chart) = chart else {
        panic!("ASCII chart should be a String");
    };
    assert!(chart.contains("Distribution guide (ASCII)"));
    assert!(chart.contains("A=mean M=median"));
    assert!(chart.contains("All 5 finite observations"));
    assert!(chart.contains("1 missing and 0 non-finite excluded"));
    assert!(chart.contains("Tukey review flags 1"));
}

#[test]
fn normal_diagram_has_svg_and_ascii_teaching_paths() {
    let svg = call_stats_builtin("stats_normal_diagram", vec![]).unwrap();
    let Value::Str(svg) = svg else {
        panic!("normal diagram should be an SVG String");
    };
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("68.27%"));
    assert!(svg.contains("95.45%"));
    assert!(svg.contains("99.73%"));
    assert!(svg.contains("not outlier cutoffs"));

    let options = Value::Record(
        RecordMap::from([
            ("format".into(), Value::Str("ascii".into())),
            ("z".into(), Value::Float(1.96)),
            ("tail".into(), Value::Str("right".into())),
        ])
        .into(),
    );
    let ascii = call_stats_builtin(
        "stats_normal_diagram",
        vec![numbers(&[-2.0, -1.0, 0.0, 1.0, 2.0]), options],
    )
    .unwrap();
    let Value::Str(ascii) = ascii else {
        panic!("normal diagram should be an ASCII String");
    };
    assert!(ascii.contains("NORMAL DISTRIBUTION: SD AREAS"));
    assert!(ascii.contains("Observed within 1 / 2 / 3 SD"));
    assert!(ascii.contains("P(Z >= 1.96) = 0.024"));
}

#[test]
fn report_visualizer_exposes_existing_svg_and_ascii_without_recalculating() {
    let report = call_stats_builtin("stats_explore", vec![numbers(&[1.0, 2.0, 3.0, 8.0])]).unwrap();
    let svg = call_stats_builtin("stats_visualize", vec![report.clone()]).unwrap();
    assert!(matches!(svg, Value::Str(value) if value.starts_with("<svg")));
    let options =
        Value::Record(RecordMap::from([("format".into(), Value::Str("ascii".into()))]).into());
    let ascii = call_stats_builtin("stats_visualize", vec![report, options]).unwrap();
    assert!(matches!(ascii, Value::Str(value) if value.contains("CENTRE + SPREAD + SCALE")));
}

#[test]
fn exploration_rejects_non_numeric_values_instead_of_silently_dropping_them() {
    let error = call_stats_builtin(
        "stats_explore",
        vec![Value::List(
            vec![Value::Int(1), Value::Str("two".into()), Value::Int(3)].into(),
        )],
    )
    .unwrap_err();
    assert!(error.to_string().contains("index 1 is Str"));
}

#[test]
fn preprocessing_distinguishes_observed_zeros_from_a_model_diagnosis() {
    let options = Value::Record(
        RecordMap::from([("data_type".to_string(), Value::Str("counts".into()))]).into(),
    );
    let report = call_stats_builtin(
        "stats_preprocess",
        vec![numbers(&[0.0, 0.0, 0.0, 1.0, 2.0, 40.0]), options],
    )
    .unwrap();
    assert_eq!(field(&report, "automatic_changes"), &Value::Bool(false));
    let Value::List(issues) = field(&report, "issues") else {
        panic!("issues should be List");
    };
    let many_zeros = issues
        .iter()
        .find(|item| field(item, "id") == &Value::Str("many_zeros".into()))
        .expect("many-zero clue should be present");
    assert_eq!(field(many_zeros, "is_diagnosis"), &Value::Bool(false));

    let Value::List(suggestions) = field(&report, "suggestions") else {
        panic!("suggestions should be List");
    };
    assert!(suggestions.iter().any(|item| {
        field(item, "name") == &Value::Str("library-size or exposure normalization".into())
            && field(item, "status") == &Value::Str("requires_more_data".into())
    }));
    assert!(suggestions
        .iter()
        .all(|item| field(item, "automatically_applied") == &Value::Bool(false)));
}

#[test]
fn table_profile_combines_integrity_missingness_and_design_clues() {
    let table = Value::Table(Table::new(
        vec![
            "subject".into(),
            "group".into(),
            "batch".into(),
            "age".into(),
        ],
        vec![
            vec![
                Value::Str("s1".into()),
                Value::Str("A".into()),
                Value::Str("b1".into()),
                Value::Int(30),
            ],
            vec![
                Value::Str("s1".into()),
                Value::Str("A".into()),
                Value::Str("b1".into()),
                Value::Nil,
            ],
            vec![
                Value::Str("s2".into()),
                Value::Str("B".into()),
                Value::Str("b2".into()),
                Value::Int(999),
            ],
            vec![
                Value::Str("s2".into()),
                Value::Str("B".into()),
                Value::Str("b2".into()),
                Value::Int(999),
            ],
        ],
    ));
    let ranges = Value::Record(
        RecordMap::from([(
            "age".into(),
            Value::Record(
                RecordMap::from([
                    ("min".into(), Value::Int(0)),
                    ("max".into(), Value::Int(120)),
                ])
                .into(),
            ),
        )])
        .into(),
    );
    let options = Value::Record(
        RecordMap::from([
            ("subject_column".into(), Value::Str("subject".into())),
            ("group_column".into(), Value::Str("group".into())),
            ("batch_column".into(), Value::Str("batch".into())),
            ("ranges".into(), ranges),
        ])
        .into(),
    );
    let report = call_stats_builtin("stats_profile", vec![table, options]).unwrap();
    assert_eq!(field(&report, "duplicate_rows"), &Value::Int(1));
    let design = field(&report, "design");
    assert_eq!(field(design, "repeated_subjects"), &Value::Int(2));
    let Value::List(issues) = field(&report, "issues") else {
        panic!("issues should be List")
    };
    assert!(issues
        .iter()
        .any(|item| field(item, "id") == &Value::Str("expected_range_violation".into())));
    let missingness = field(&report, "missingness");
    assert_eq!(field(missingness, "complete_rows"), &Value::Int(3));
}

#[test]
fn transform_preview_is_non_mutating_and_reports_scale_change() {
    let report = call_stats_builtin(
        "stats_transform_preview",
        vec![numbers(&[0.0, 1.0, 9.0, 99.0]), Value::Str("log1p".into())],
    )
    .unwrap();
    assert_eq!(field(&report, "input_modified"), &Value::Bool(false));
    assert_eq!(field(&report, "rank_order_preserved"), &Value::Bool(true));
    assert!(float_field(&report, "span_ratio") < 0.1);
    let Value::List(values) = field(&report, "values") else {
        panic!("values should be List")
    };
    assert_eq!(values[0], Value::Float(0.0));
}

#[test]
fn uncertainty_is_seeded_and_supports_group_differences() {
    let options = Value::Record(
        RecordMap::from([
            ("statistic".into(), Value::Str("difference_mean".into())),
            ("other".into(), numbers(&[4.0, 5.0, 6.0, 7.0])),
            ("repetitions".into(), Value::Int(500)),
            ("seed".into(), Value::Int(7)),
        ])
        .into(),
    );
    let first = call_stats_builtin(
        "stats_uncertainty",
        vec![numbers(&[1.0, 2.0, 3.0, 4.0]), options.clone()],
    )
    .unwrap();
    let second = call_stats_builtin(
        "stats_uncertainty",
        vec![numbers(&[1.0, 2.0, 3.0, 4.0]), options],
    )
    .unwrap();
    assert_eq!(field(&first, "lower"), field(&second, "lower"));
    assert_eq!(field(&first, "upper"), field(&second, "upper"));
    assert_eq!(
        field(&first, "standard_error"),
        field(&second, "standard_error")
    );
    assert!((float_field(&first, "estimate") + 3.0).abs() < 1e-12);
    assert!(float_field(&first, "lower") <= float_field(&first, "estimate"));
    assert!(float_field(&first, "upper") >= float_field(&first, "estimate"));
}

#[test]
fn diagnostic_visuals_have_ascii_and_svg_paths() {
    let ascii_options =
        Value::Record(RecordMap::from([("format".into(), Value::Str("ascii".into()))]).into());
    let qq = call_stats_builtin(
        "stats_normal_qq_plot",
        vec![numbers(&[1.0, 2.0, 3.0, 4.0, 5.0]), ascii_options.clone()],
    )
    .unwrap();
    assert!(matches!(qq, Value::Str(ref chart) if chart.contains("Normal Q-Q diagnostic (ASCII)")));
    let relationship = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[1.0, 2.0, 3.0]),
            numbers(&[2.0, 4.0, 6.0]),
            ascii_options.clone(),
        ],
    )
    .unwrap();
    assert!(matches!(relationship, Value::Str(ref chart) if chart.contains("complete pairs")));
    let relationship_band = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[1.0, 2.0, 3.0, 4.0]),
            numbers(&[2.1, 3.9, 6.2, 7.8]),
            Value::Record(
                RecordMap::from([("interval".into(), Value::Str("prediction".into()))]).into(),
            ),
        ],
    )
    .unwrap();
    assert!(
        matches!(relationship_band, Value::Str(ref svg) if svg.contains("<polygon") && svg.contains("prediction band"))
    );
    let relationship_points_only = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[1.0, 2.0, 3.0, 4.0]),
            numbers(&[2.1, 3.9, 6.2, 7.8]),
            Value::Record(RecordMap::from([("fit".into(), Value::Bool(false))]).into()),
        ],
    )
    .unwrap();
    assert!(matches!(relationship_points_only, Value::Str(ref svg)
        if svg.contains("Points only; no fitted model is drawn")
            && !svg.contains("Line: least-squares fit")));
    let points_only_interval = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[1.0, 2.0, 3.0, 4.0]),
            numbers(&[2.1, 3.9, 6.2, 7.8]),
            Value::Record(
                RecordMap::from([
                    ("fit".into(), Value::Bool(false)),
                    ("interval".into(), Value::Str("confidence".into())),
                ])
                .into(),
            ),
        ],
    );
    assert!(matches!(points_only_interval, Err(ref error)
        if error.to_string().contains("interval bands require fit: true")));
    let grouped_relationship = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[150.0, 160.0, 170.0, 155.0, 165.0, 175.0]),
            numbers(&[50.0, 60.0, 72.0, 58.0, 70.0, 84.0]),
            Value::Record(
                RecordMap::from([
                    (
                        "group".into(),
                        strings(&["female", "female", "female", "male", "male", "male"]),
                    ),
                    ("interval".into(), Value::Str("confidence".into())),
                    ("theme".into(), Value::Str("ggplot".into())),
                    ("legend_title".into(), Value::Str("Gender".into())),
                ])
                .into(),
            ),
        ],
    )
    .unwrap();
    assert!(matches!(grouped_relationship, Value::Str(ref svg)
        if svg.contains("#f8766d")
            && svg.contains("#00bfc4")
            && svg.contains("female")
            && svg.contains("male")
            && svg.contains("95% confidence bands")
            && svg.contains("#ebebeb")));
    let grouped_points_only = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[150.0, 160.0, 170.0, 155.0, 165.0, 175.0]),
            numbers(&[50.0, 60.0, 72.0, 58.0, 70.0, 84.0]),
            Value::Record(
                RecordMap::from([
                    (
                        "group".into(),
                        strings(&["female", "female", "female", "male", "male", "male"]),
                    ),
                    ("fit".into(), Value::Bool(false)),
                    ("legend_title".into(), Value::Str("Gender".into())),
                ])
                .into(),
            ),
        ],
    )
    .unwrap();
    assert!(matches!(grouped_points_only, Value::Str(ref svg)
        if svg.contains("#f8766d")
            && svg.contains("#00bfc4")
            && svg.contains("no fitted model is drawn")
            && !svg.contains("group least-squares fits")));
    let pinned_group_palette = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[1.0, 2.0, 3.0]),
            numbers(&[1.0, 4.0, 9.0]),
            Value::Record(
                RecordMap::from([
                    ("group".into(), strings(&["NA", "TRUE", "FALSE"])),
                    ("fit".into(), Value::Bool(false)),
                    ("group_order".into(), strings(&["FALSE", "TRUE", "NA"])),
                    ("colors".into(), strings(&["#F8766D", "#00BFC4", "#999999"])),
                ])
                .into(),
            ),
        ],
    )
    .unwrap();
    assert!(matches!(pinned_group_palette, Value::Str(ref svg)
        if svg.contains("#F8766D") && svg.contains("#00BFC4") && svg.contains("#999999")));
    let grouped_sized_points = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[1.0, 2.0, 3.0, 4.0]),
            numbers(&[-1.0, 1.0, -2.0, 2.0]),
            Value::Record(
                RecordMap::from([
                    ("group".into(), strings(&["No", "Yes", "No", "Yes"])),
                    ("size".into(), numbers(&[20.0, 40.0, 60.0, 80.0])),
                    ("fit".into(), Value::Bool(false)),
                    (
                        "legend_title".into(),
                        Value::Str("Physical activity".into()),
                    ),
                    ("size_legend_title".into(), Value::Str("Age".into())),
                ])
                .into(),
            ),
        ],
    )
    .unwrap();
    assert!(matches!(grouped_sized_points, Value::Str(ref svg)
        if svg.contains("Physical activity")
            && svg.contains("Age")
            && svg.contains("Point area is scaled by Age")
            && svg.contains("r=\"2.0\"")
            && svg.contains("r=\"7.0\"")));
    let categories = call_stats_builtin(
        "stats_categorical_plot",
        vec![strings(&["a", "b", "a"]), ascii_options],
    )
    .unwrap();
    assert!(matches!(categories, Value::Str(ref chart) if chart.contains("Categorical frequency")));
    let group_svg = call_stats_builtin(
        "stats_group_plot",
        vec![
            numbers(&[1.0, 2.0, 4.0, 5.0]),
            strings(&["a", "a", "b", "b"]),
        ],
    )
    .unwrap();
    assert!(matches!(group_svg, Value::Str(ref svg) if svg.starts_with("<svg")));
    let source_box_svg = call_stats_builtin(
        "stats_group_plot",
        vec![
            numbers(&[1.0, 2.0, 4.0, 5.0]),
            strings(&["a", "a", "b", "b"]),
            Value::Record(
                RecordMap::from([
                    ("theme".into(), Value::Str("ggplot".into())),
                    ("fill".into(), Value::Str("group".into())),
                    ("show_n".into(), Value::Bool(false)),
                    ("x_label".into(), Value::Str("dataset".into())),
                    ("title".into(), Value::Str("".into())),
                ])
                .into(),
            ),
        ],
    )
    .unwrap();
    assert!(matches!(source_box_svg, Value::Str(ref svg)
        if svg.contains(">dataset</text>") && !svg.contains("n=2")));
    let missing_group_svg = call_stats_builtin(
        "stats_group_plot",
        vec![
            numbers(&[20.0, 21.0, 22.0, 23.0, 24.0, 25.0, 26.0, 27.0]),
            Value::List(
                vec![
                    Value::Str("Current".into()),
                    Value::Str("Current".into()),
                    Value::Str("Former".into()),
                    Value::Str("Former".into()),
                    Value::Str("Never".into()),
                    Value::Str("Never".into()),
                    Value::Nil,
                    Value::Nil,
                ]
                .into(),
            ),
            Value::Record(
                RecordMap::from([
                    ("theme".into(), Value::Str("classic".into())),
                    ("points".into(), Value::Str("outliers".into())),
                    ("missing_label".into(), Value::Str("NA".into())),
                ])
                .into(),
            ),
        ],
    )
    .unwrap();
    assert!(matches!(missing_group_svg, Value::Str(ref svg)
        if svg.contains(">NA</text>")
            && svg.matches("fill=\"#ffffff\" stroke=\"#333333\" stroke-width=\"1.42\"").count() == 4));
    let ordered_group_svg = call_stats_builtin(
        "stats_group_plot",
        vec![
            numbers(&[20.0, 21.0, 22.0, 23.0, 24.0, 25.0]),
            strings(&["Current", "Current", "Former", "Former", "Never", "Never"]),
            Value::Record(
                RecordMap::from([(
                    "group_order".into(),
                    strings(&["Never", "Current", "Former"]),
                )])
                .into(),
            ),
        ],
    )
    .unwrap();
    let Value::Str(ordered_group_svg) = ordered_group_svg else {
        panic!("ordered group plot should be SVG");
    };
    assert!(
        ordered_group_svg.find(">Never</text>").unwrap()
            < ordered_group_svg.find(">Current</text>").unwrap()
    );
    let alias = call_stats_builtin("normal_qq_plot", vec![numbers(&[1.0, 2.0, 3.0, 4.0])]).unwrap();
    assert!(matches!(alias, Value::Str(ref svg) if svg.starts_with("<svg")));
}

#[test]
fn scatterplot_matrix_supports_square_boxed_panels_and_parameterized_spacing() {
    let data = numeric_table(&[
        ("V2", &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]),
        ("V3", &[1.1, 1.8, 3.4, 3.7, 5.5, 5.6, 7.2, 7.8]),
        ("V4", &[8.0, 6.7, 6.1, 5.2, 3.9, 3.2, 2.0, 1.3]),
    ]);
    let ordinary = call_stats_builtin(
        "scatterplot_matrix",
        vec![
            data.clone(),
            Value::Record(RecordMap::from([("title".into(), Value::Str("".into()))]).into()),
        ],
    )
    .unwrap();
    let Value::Str(ordinary) = ordinary else {
        panic!("matrix should be an SVG String");
    };
    assert!(ordinary.contains(r#"width="616" height="496""#));
    assert!(!ordinary.contains(r##"fill="none" stroke="#000000" stroke-width="1.00""##));

    let ticks = Value::Record(
        RecordMap::from([(
            "V2".into(),
            Value::List((1..=8).map(Value::Int).collect::<Vec<_>>().into()),
        )])
        .into(),
    );
    let boxed = call_stats_builtin(
        "scatterplot_matrix",
        vec![
            data,
            Value::Record(
                RecordMap::from([
                    ("title".into(), Value::Str("".into())),
                    ("boxed_panels".into(), Value::Bool(true)),
                    ("panel_size".into(), Value::Float(100.0)),
                    ("margin".into(), Value::Float(30.0)),
                    ("panel_gap".into(), Value::Float(10.0)),
                    ("padding".into(), Value::Float(7.0)),
                    ("ticks".into(), ticks),
                ])
                .into(),
            ),
        ],
    )
    .unwrap();
    let Value::Str(boxed) = boxed else {
        panic!("matrix should be an SVG String");
    };
    assert!(boxed.contains(r#"width="380" height="380""#));
    assert!(boxed.contains(r#"x="140.0" y="30.0" width="100.0" height="100.0""#));
    assert!(
        boxed.contains(r##"<circle cx="150.2" cy="119.8" r="1.7" fill="none" stroke="#000000""##)
    );
    assert_eq!(
        boxed
            .matches(r##"fill="none" stroke="#000000" stroke-width="1.00""##)
            .count(),
        9
    );
    assert!(boxed.contains("#00CD00"));
    assert!(boxed.contains("#FF0000"));
    assert!(boxed.contains("stroke-dasharray"));
    assert!(boxed.contains(">1</text>") && boxed.contains(">8</text>"));
}

#[test]
fn categorical_and_missingness_svg_descriptions_disclose_the_geometry() {
    let categories = Value::List(
        vec![
            Value::Str("case".into()),
            Value::Nil,
            Value::Str("control".into()),
            Value::Str("case".into()),
        ]
        .into(),
    );
    let categorical = call_stats_builtin("stats_categorical_plot", vec![categories]).unwrap();
    assert!(matches!(categorical, Value::Str(ref svg)
        if svg.contains("<desc>Bar chart of 2 observed categories from 4 values; 1 value is missing. Categories retain first-observed order.</desc>")));

    let table = Value::Table(Table::new(
        vec!["a".into(), "b".into()],
        vec![
            vec![Value::Int(1), Value::Nil],
            vec![Value::Float(f64::NAN), Value::Int(2)],
        ],
    ));
    let missingness = call_stats_builtin("stats_missingness_plot", vec![table]).unwrap();
    assert!(matches!(missingness, Value::Str(ref svg)
        if svg.contains("<desc>Missingness grid displaying 2 of 2 rows and 2 of 2 columns. Full-data missing count is 2 cells; display strides are row 1 and column 1.</desc>")));
}

#[test]
fn normalization_guidance_audits_the_complete_matrix_without_applying_it() {
    let matrix = Value::List(
        vec![
            Value::List(vec![Value::Int(0), Value::Int(1), Value::Int(2)].into()),
            Value::List(vec![Value::Int(0), Value::Int(10), Value::Int(20)].into()),
        ]
        .into(),
    );
    let report = call_stats_builtin("stats_normalization_guide", vec![matrix]).unwrap();
    assert_eq!(field(&report, "rows"), &Value::Int(2));
    assert_eq!(field(&report, "cells"), &Value::Int(6));
    assert_eq!(field(&report, "zeros"), &Value::Int(2));
    assert_eq!(field(&report, "automatic_changes"), &Value::Bool(false));
    assert!((float_field(&report, "sample_total_ratio") - 10.0).abs() < 1e-12);
}

#[test]
fn sparse_normalization_and_missingness_visuals_preserve_sparse_semantics() {
    let sparse = SparseMatrix::from_triplets(&[0, 1], &[1, 2], &[1.0, 2.0], 2, 3);
    let report = call_stats_builtin(
        "stats_normalization_guide",
        vec![Value::SparseMatrix(sparse.into())],
    )
    .unwrap();
    assert_eq!(field(&report, "cells"), &Value::Int(6));
    assert_eq!(field(&report, "zeros"), &Value::Int(4));
    assert!((float_field(&report, "sample_total_ratio") - 2.0).abs() < 1e-12);

    let table = Value::Table(Table::new(
        vec!["a".into(), "b".into()],
        vec![
            vec![Value::Int(1), Value::Nil],
            vec![Value::Nil, Value::Int(2)],
        ],
    ));
    let options =
        Value::Record(RecordMap::from([("format".into(), Value::Str("ascii".into()))]).into());
    let plot = call_stats_builtin("stats_missingness_plot", vec![table, options]).unwrap();
    assert!(
        matches!(plot, Value::Str(ref chart) if chart.contains("X=missing/non-finite") && chart.contains("row 1, column 1"))
    );
}

#[test]
fn correlation_uncertainty_and_shape_clues_are_non_diagnostic() {
    let options = Value::Record(
        RecordMap::from([
            ("statistic".into(), Value::Str("pearson".into())),
            ("y".into(), numbers(&[2.0, 4.0, 5.5, 8.0, 10.5])),
            ("repetitions".into(), Value::Int(400)),
            ("seed".into(), Value::Int(19)),
        ])
        .into(),
    );
    let uncertainty = call_stats_builtin(
        "stats_uncertainty",
        vec![numbers(&[1.0, 2.0, 3.0, 4.0, 5.0]), options],
    )
    .unwrap();
    assert_eq!(
        field(&uncertainty, "statistic"),
        &Value::Str("pearson".into())
    );
    assert!(float_field(&uncertainty, "lower") <= float_field(&uncertainty, "estimate"));

    let values = (0..20)
        .map(|index| {
            if index < 10 {
                index as f64 * 0.1
            } else {
                10.0 + index as f64 * 0.1
            }
        })
        .collect::<Vec<_>>();
    let shape = call_stats_builtin("stats_shape", vec![numbers(&values)]).unwrap();
    let evidence = field(&shape, "evidence");
    assert_eq!(
        field(evidence, "multimodality_diagnosed"),
        &Value::Bool(false)
    );
    assert_eq!(field(evidence, "normality_diagnosed"), &Value::Bool(false));
}

#[test]
fn association_screen_uses_type_appropriate_effect_sizes_and_bounds_work() {
    let table = Value::Table(Table::new(
        vec!["x".into(), "y".into(), "group".into(), "batch".into()],
        (0..8)
            .map(|index| {
                vec![
                    Value::Int(index + 1),
                    Value::Float(
                        2.0 * (index + 1) as f64 + if index % 2 == 0 { 0.1 } else { -0.1 },
                    ),
                    Value::Str(if index < 4 { "A" } else { "B" }.into()),
                    Value::Str(if index < 4 { "one" } else { "two" }.into()),
                ]
            })
            .collect(),
    ));
    let report = call_stats_builtin("stats_associations", vec![table]).unwrap();
    assert_eq!(
        field(&report, "hypothesis_tests_performed"),
        &Value::Bool(false)
    );
    assert!(record_int_for_test(&report, "pairs_computed") >= 3);
    assert!(record_int_for_test(&report, "high_association_pairs") >= 2);
    let Value::List(pairs) = field(&report, "pairs") else {
        panic!("pairs should be a List")
    };
    assert!(pairs
        .iter()
        .any(|pair| field(pair, "kind") == &Value::Str("numeric_numeric".into())));
    assert!(pairs
        .iter()
        .any(|pair| field(pair, "kind") == &Value::Str("categorical_categorical".into())));
    assert!(pairs
        .iter()
        .any(|pair| field(pair, "kind") == &Value::Str("categorical_numeric".into())));

    let limited_options =
        Value::Record(RecordMap::from([("max_pairs".into(), Value::Int(1))]).into());
    let limited = call_stats_builtin(
        "stats_associations",
        vec![
            Value::Table(Table::new(
                vec!["a".into(), "b".into(), "c".into()],
                vec![
                    vec![Value::Int(1), Value::Int(2), Value::Int(3)],
                    vec![Value::Int(2), Value::Int(4), Value::Int(6)],
                    vec![Value::Int(3), Value::Int(6), Value::Int(9)],
                ],
            )),
            limited_options,
        ],
    )
    .unwrap();
    assert_eq!(field(&limited, "pairs_returned"), &Value::Int(1));
    assert_eq!(field(&limited, "pairs_truncated"), &Value::Bool(true));
}

fn record_int_for_test(value: &Value, name: &str) -> i64 {
    match field(value, name) {
        Value::Int(value) => *value,
        other => panic!("expected integer field {name}, got {other:?}"),
    }
}

#[test]
fn guided_scan_and_ascii_overview_link_evidence_to_non_mutating_actions() {
    let table = Value::Table(Table::new(
        vec!["subject".into(), "group".into(), "value".into()],
        vec![
            vec![
                Value::Str("s1".into()),
                Value::Str("A".into()),
                Value::Int(1),
            ],
            vec![Value::Str("s2".into()), Value::Str("A".into()), Value::Nil],
            vec![
                Value::Str("s3".into()),
                Value::Str("B".into()),
                Value::Int(30),
            ],
            vec![
                Value::Str("s3".into()),
                Value::Str("B".into()),
                Value::Int(30),
            ],
        ],
    ));
    let scan_options = Value::Record(
        RecordMap::from([("subject_column".into(), Value::Str("subject".into()))]).into(),
    );
    let scan = call_stats_builtin("stats_scan", vec![table.clone(), scan_options]).unwrap();
    assert_eq!(field(&scan, "automatic_changes"), &Value::Bool(false));
    assert_eq!(
        field(&scan, "automatic_test_selection"),
        &Value::Bool(false)
    );
    let Value::List(recommendations) = field(&scan, "recommendations") else {
        panic!("recommendations should be a List")
    };
    assert!(recommendations
        .iter()
        .any(|item| field(item, "id") == &Value::Str("inspect_missingness".into())));
    assert!(recommendations
        .iter()
        .any(|item| field(item, "id") == &Value::Str("verify_duplicates".into())));
    assert!(recommendations
        .iter()
        .all(|item| field(item, "automatically_applied") == &Value::Bool(false)));
    let associations = field(&scan, "associations");
    let Value::List(skipped) = field(associations, "skipped_declared") else {
        panic!("skipped_declared should be a List")
    };
    assert_eq!(skipped.as_ref(), &[Value::Str("subject".into())]);

    let overview = call_stats_builtin("stats_overview_ascii", vec![table]).unwrap();
    assert!(
        matches!(overview, Value::Str(ref output) if output.contains("BioLang dataset overview") && output.contains("median=") && output.contains("top="))
    );
}

#[test]
fn simple_linear_diagnostics_report_residual_clues_and_dual_plots() {
    let x = numbers(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    let y = numbers(&[2.1, 3.9, 6.2, 7.8, 10.4, 11.7, 14.2, 15.8]);
    let report =
        call_stats_builtin("stats_linear_diagnostics", vec![x.clone(), y.clone()]).unwrap();
    assert_eq!(field(&report, "complete_pairs"), &Value::Int(8));
    assert!((float_field(&report, "slope") - 1.98).abs() < 0.05);
    assert_eq!(field(&report, "input_modified"), &Value::Bool(false));
    assert!(matches!(field(&report, "residuals"), Value::List(values) if values.len() == 8));

    let ascii_options = Value::Record(
        RecordMap::from([
            ("format".into(), Value::Str("ascii".into())),
            ("view".into(), Value::Str("residuals".into())),
        ])
        .into(),
    );
    let residual_plot = call_stats_builtin(
        "stats_linear_diagnostic_plot",
        vec![x.clone(), y.clone(), ascii_options],
    )
    .unwrap();
    assert!(
        matches!(residual_plot, Value::Str(ref output) if output.contains("Residuals versus fitted (ASCII)"))
    );
    let qq_options =
        Value::Record(RecordMap::from([("view".into(), Value::Str("qq".into()))]).into());
    let qq_plot =
        call_stats_builtin("stats_linear_diagnostic_plot", vec![x, y, qq_options]).unwrap();
    assert!(matches!(qq_plot, Value::Str(ref output) if output.starts_with("<svg")));
}

#[test]
fn missingness_and_design_reports_expose_patterns_and_dependence_clues() {
    let table = Value::Table(Table::new(
        vec![
            "subject".into(),
            "group".into(),
            "time".into(),
            "marker".into(),
            "outcome".into(),
        ],
        vec![
            vec![
                Value::Str("s1".into()),
                Value::Str("A".into()),
                Value::Int(0),
                Value::Nil,
                Value::Float(1.0),
            ],
            vec![
                Value::Str("s1".into()),
                Value::Str("B".into()),
                Value::Int(1),
                Value::Nil,
                Value::Float(2.0),
            ],
            vec![
                Value::Str("s2".into()),
                Value::Str("A".into()),
                Value::Int(0),
                Value::Float(5.0),
                Value::Float(10.0),
            ],
            vec![
                Value::Str("s2".into()),
                Value::Str("B".into()),
                Value::Int(1),
                Value::Float(6.0),
                Value::Float(12.0),
            ],
        ],
    ));
    let options = Value::Record(
        RecordMap::from([
            ("subject_column".into(), Value::Str("subject".into())),
            ("group_column".into(), Value::Str("group".into())),
            ("time_column".into(), Value::Str("time".into())),
        ])
        .into(),
    );
    let profile = call_stats_builtin("stats_profile", vec![table, options]).unwrap();
    let missingness = field(&profile, "missingness");
    assert!(matches!(field(missingness, "patterns"), Value::List(values) if values.len() == 2));
    assert!(
        matches!(field(missingness, "observed_missing_comparisons"), Value::List(values) if !values.is_empty())
    );
    let design = field(&profile, "design");
    let Value::List(clues) = field(design, "design_clues") else {
        panic!("design_clues should be a List")
    };
    assert!(clues
        .iter()
        .any(|clue| field(clue, "id") == &Value::Str("paired_or_crossover_clue".into())));
    assert!(clues
        .iter()
        .any(|clue| field(clue, "id") == &Value::Str("longitudinal_clue".into())));
    assert_eq!(
        field(design, "independence_established"),
        &Value::Bool(false)
    );
}

#[test]
fn distribution_family_screen_is_scale_sensitive_but_non_selecting() {
    let report = call_stats_builtin(
        "stats_distribution_clues",
        vec![numbers(&[0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 4.0, 9.0, 15.0])],
    )
    .unwrap();
    assert_eq!(field(&report, "nonnegative_integers"), &Value::Bool(true));
    assert_eq!(field(&report, "model_selected"), &Value::Bool(false));
    assert!(float_field(&report, "variance_mean_ratio") > 1.0);
    let Value::List(candidates) = field(&report, "candidates") else {
        panic!("candidates should be a List")
    };
    assert_eq!(candidates.len(), 4);
    assert!(candidates.iter().any(|candidate| {
        field(candidate, "name") == &Value::Str("negative_binomial".into())
            && field(candidate, "available") == &Value::Bool(true)
    }));
}

#[test]
fn multivariable_diagnostics_encode_categories_interactions_and_validation() {
    let predictors = Value::Table(Table::new(
        vec!["age".into(), "group".into()],
        (0..16)
            .map(|index| {
                vec![
                    Value::Float(20.0 + index as f64),
                    Value::Str(if index % 2 == 0 { "A" } else { "B" }.into()),
                ]
            })
            .collect(),
    ));
    let outcome = numbers(
        &(0..16)
            .map(|index| {
                let age = 20.0 + index as f64;
                1.0 + 2.0 * age
                    + if index % 2 == 0 { 0.0 } else { 5.0 + 0.1 * age }
                    + (index % 3) as f64 * 0.05
            })
            .collect::<Vec<_>>(),
    );
    let options = Value::Record(
        RecordMap::from([
            (
                "interactions".into(),
                Value::List(vec![Value::Str("age:group".into())].into()),
            ),
            ("validation_folds".into(), Value::Int(4)),
            ("include_values".into(), Value::Bool(true)),
        ])
        .into(),
    );
    let report = call_stats_builtin(
        "stats_multiple_linear_diagnostics",
        vec![predictors, outcome, options],
    )
    .unwrap();
    assert_eq!(field(&report, "complete_rows"), &Value::Int(16));
    assert_eq!(field(&report, "encoded_predictors"), &Value::Int(3));
    assert_eq!(field(&report, "validation_folds"), &Value::Int(4));
    assert!(float_field(&report, "validation_rmse").is_finite());
    assert!(
        matches!(field(&report, "fitted_intervals"), Value::List(values) if values.len() == 16)
    );
    assert_eq!(field(&report, "input_modified"), &Value::Bool(false));
}

#[test]
fn report_and_sparse_omics_profile_are_notebook_and_memory_friendly() {
    let table = Value::Table(Table::new(
        vec!["group".into(), "value".into()],
        vec![
            vec![Value::Str("A".into()), Value::Int(1)],
            vec![Value::Str("A".into()), Value::Nil],
            vec![Value::Str("B".into()), Value::Int(8)],
        ],
    ));
    let options = Value::Record(
        RecordMap::from([
            ("format".into(), Value::Str("html".into())),
            ("title".into(), Value::Str("Study <review>".into())),
            ("seed".into(), Value::Int(7)),
        ])
        .into(),
    );
    let report = call_stats_builtin("stats_report", vec![table, options]).unwrap();
    assert_eq!(field(&report, "mime_type"), &Value::Str("text/html".into()));
    assert!(
        matches!(field(&report, "content"), Value::Str(content) if content.starts_with("<!doctype html>") && content.contains("Study &lt;review&gt;") && !content.contains("<script"))
    );
    assert_eq!(field(&report, "automatic_changes"), &Value::Bool(false));

    let sparse =
        SparseMatrix::from_triplets(&[0, 0, 1, 2], &[0, 2, 1, 3], &[2.0, 1.0, 4.0, 9.0], 3, 4);
    let omics_options = Value::Record(
        RecordMap::from([
            ("modality".into(), Value::Str("single_cell".into())),
            ("sample_axis".into(), Value::Str("rows".into())),
        ])
        .into(),
    );
    let omics = call_stats_builtin(
        "stats_omics_profile",
        vec![Value::SparseMatrix(sparse.into()), omics_options],
    )
    .unwrap();
    assert_eq!(field(&omics, "samples"), &Value::Int(3));
    assert_eq!(field(&omics, "features"), &Value::Int(4));
    assert_eq!(field(&omics, "zeros"), &Value::Int(8));
    assert!(
        matches!(field(&omics, "memory_behavior"), Value::Str(value) if value.contains("never densify"))
    );
}

#[test]
fn grouped_validation_keeps_subject_rows_in_the_same_fold() {
    let predictors = Value::Table(Table::new(
        vec!["subject".into(), "dose".into()],
        (0..12)
            .map(|index| {
                vec![
                    Value::Str(format!("s{}", index / 2)),
                    Value::Float(index as f64),
                ]
            })
            .collect(),
    ));
    let outcome = numbers(
        &(0..12)
            .map(|index| 3.0 + 1.5 * index as f64 + (index / 2) as f64 * 0.1)
            .collect::<Vec<_>>(),
    );
    let options = Value::Record(
        RecordMap::from([
            (
                "validation_group_column".into(),
                Value::Str("subject".into()),
            ),
            ("validation_folds".into(), Value::Int(3)),
        ])
        .into(),
    );
    let report = call_stats_builtin(
        "stats_multiple_linear_diagnostics",
        vec![predictors, outcome, options],
    )
    .unwrap();
    assert_eq!(field(&report, "encoded_predictors"), &Value::Int(1));
    assert_eq!(field(&report, "validation_groups"), &Value::Int(6));
    assert_eq!(field(&report, "validation_folds"), &Value::Int(3));
    assert_eq!(
        field(&report, "validation_method"),
        &Value::Str("group-held-out deterministic folds".into())
    );
}

#[test]
fn robust_weighted_and_time_series_diagnostics_are_explicit_sensitivity_checks() {
    let predictors = Value::Table(Table::new(
        vec!["x".into()],
        (1..=10)
            .map(|value| vec![Value::Float(value as f64)])
            .collect(),
    ));
    let outcome = numbers(&[2.0, 4.1, 5.9, 8.0, 10.1, 12.0, 14.0, 16.1, 18.0, 80.0]);
    let robust =
        call_stats_builtin("stats_robust_linear_diagnostics", vec![predictors, outcome]).unwrap();
    assert_eq!(
        field(&robust, "formal_inference_provided"),
        &Value::Bool(false)
    );
    assert!(float_field(&robust, "minimum_weight") < 0.1);
    assert!(matches!(field(&robust, "coefficients"), Value::List(values) if values.len() == 2));

    let weighted = call_stats_builtin(
        "stats_weighted_summary",
        vec![numbers(&[1.0, 2.0, 10.0]), numbers(&[1.0, 1.0, 8.0])],
    )
    .unwrap();
    assert!((float_field(&weighted, "weighted_mean") - 8.3).abs() < 1e-12);
    assert!(float_field(&weighted, "effective_sample_size") < 2.0);
    assert_eq!(
        field(&weighted, "formal_survey_inference_provided"),
        &Value::Bool(false)
    );

    let series = call_stats_builtin(
        "stats_time_series_diagnostics",
        vec![numbers(&[
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0,
        ])],
    )
    .unwrap();
    assert!(float_field(&series, "order_correlation") > 0.99);
    assert_eq!(field(&series, "model_selected"), &Value::Bool(false));
    assert!(
        matches!(field(&series, "autocorrelations"), Value::List(values) if !values.is_empty())
    );
    assert!(matches!(field(&series, "ascii"), Value::Str(value) if value.contains("Ljung-Box")));
}

#[test]
fn cluster_diagnostics_quantify_declared_non_independence_without_fitting_a_model() {
    let report = call_stats_builtin(
        "stats_cluster_diagnostics",
        vec![
            numbers(&[1.0, 1.2, 5.0, 5.2, 9.0, 9.2, 13.0, 13.2]),
            Value::List(
                ["a", "a", "b", "b", "c", "c", "d", "d"]
                    .into_iter()
                    .map(|value| Value::Str(value.into()))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ],
    )
    .unwrap();
    assert_eq!(field(&report, "clusters"), &Value::Int(4));
    assert!(float_field(&report, "intraclass_correlation") > 0.9);
    assert!(float_field(&report, "approximate_effective_sample_size") < 5.0);
    assert_eq!(field(&report, "mixed_model_fitted"), &Value::Bool(false));
    assert!(
        matches!(field(&report, "ascii"), Value::Str(value) if value.contains("no mixed model fitted"))
    );
}

#[test]
fn means_guide_pairs_each_centre_with_a_compatible_spread() {
    let options =
        Value::Record(RecordMap::from([("trim_fraction".into(), Value::Float(0.25))]).into());
    let report =
        call_stats_builtin("stats_means", vec![numbers(&[1.0, 2.0, 4.0, 8.0]), options]).unwrap();
    assert!((float_field(&report, "arithmetic_mean") - 3.75).abs() < 1e-12);
    assert!((float_field(&report, "geometric_mean") - 8.0_f64.sqrt()).abs() < 1e-12);
    assert!((float_field(&report, "harmonic_mean") - 2.1333333333333333).abs() < 1e-12);
    assert!((float_field(&report, "trimmed_mean") - 3.0).abs() < 1e-12);
    assert_eq!(field(&report, "automatic_choice"), &Value::Bool(false));
    assert!(
        matches!(field(&report, "centre_spread_pairs"), Value::List(values) if values.len() == 7)
    );
}


// ── Degenerate inputs ────────────────────────────────────────────────
//
// The suite had no empty-input test at all, which is how a single-observation
// summary came to report a standard deviation of 0.0 and then recommend
// quoting it. These cover the three shapes that break statistics: nothing,
// one value, and no variance.

/// Every guided entry point refuses an empty input by name, rather than
/// dividing by zero or returning an empty record that reads like a result.
#[test]
fn guided_entry_points_reject_empty_input_by_name() {
    let cases: &[(&str, Vec<Value>)] = &[
        ("stats_explore", vec![numbers(&[])]),
        ("stats_shape", vec![numbers(&[])]),
        ("stats_means", vec![numbers(&[])]),
        ("stats_uncertainty", vec![numbers(&[])]),
        ("stats_distribution_clues", vec![numbers(&[])]),
        ("stats_distribution_ascii", vec![numbers(&[])]),
        ("stats_relationship", vec![numbers(&[]), numbers(&[])]),
        ("stats_compare", vec![numbers(&[]), strings(&[])]),
        ("stats_categories", vec![numbers(&[])]),
    ];
    for (name, args) in cases {
        let error = call_stats_builtin(name, args.clone())
            .expect_err(&format!("{name} should reject an empty input"));
        let rendered = format!("{error:?}");
        assert!(
            rendered.contains(name),
            "{name} should name itself in its error, got {rendered}"
        );
    }
}

/// A single observation has no sample spread. Reporting zero would claim the
/// data has none, when what is true is that it cannot be measured.
#[test]
fn a_single_observation_reports_no_spread_rather_than_zero() {
    let report = call_stats_builtin("stats_explore", vec![numbers(&[5.0])]).unwrap();
    let summary = field(&report, "summary");
    assert_eq!(field(summary, "sd"), &Value::Nil);
    assert_eq!(field(summary, "variance"), &Value::Nil);
    assert!((float_field(summary, "mean") - 5.0).abs() < 1e-12);

    // and it must not recommend quoting a spread that does not exist
    let suggestion = field(&report, "suggestion");
    let spread = field(suggestion, "spread").as_str().unwrap().to_string();
    assert!(
        !spread.contains("standard deviation") && !spread.contains("IQR"),
        "n=1 must not recommend a spread, got {spread:?}"
    );
    assert!(
        matches!(field(field(&report, "visual_guide"), "sd_bands"), Value::List(items) if items.is_empty())
    );

    // and the reason must be disclosed as a clue, not left silent
    let Value::List(clues) = field(&report, "clues") else {
        panic!("clues should be a List");
    };
    let ids = clues
        .iter()
        .filter_map(|clue| field(clue, "id").as_str().map(str::to_string))
        .collect::<Vec<_>>();
    assert!(
        ids.iter().any(|id| id == "single_observation"),
        "n=1 should be disclosed, got clues {ids:?}"
    );
}

/// Constant input has zero variance, so correlation is undefined. Reporting
/// zero would assert "no relationship" for something unknowable, and the
/// p-value derived from it came out as a confident 1.0.
#[test]
fn correlation_of_a_constant_variable_is_undefined_not_zero() {
    let constant = numbers(&[1.0, 1.0, 1.0]);
    let varying = numbers(&[1.0, 2.0, 3.0]);

    let report = call_stats_builtin(
        "stats_relationship",
        vec![constant.clone(), varying.clone()],
    )
    .unwrap();
    assert_eq!(
        field(&report, "pearson"),
        &Value::Nil,
        "the guided layer reports an undefined correlation as absent"
    );

    // The Float-returning builtins cannot express absence, so they agree on NaN.
    let bare = call_stats_builtin("cor", vec![constant, varying]).unwrap();
    let Value::Float(value) = bare else {
        panic!("cor should return a Float, got {bare:?}");
    };
    assert!(value.is_nan(), "cor of a constant variable should be NaN");
}

/// A constant variable still has a defined mean, median and IQR: only the
/// spread-based quantities are affected, and the summary should say so.
#[test]
fn constant_input_keeps_the_quantities_that_are_still_defined() {
    let report = call_stats_builtin("stats_explore", vec![numbers(&[5.0, 5.0, 5.0, 5.0])]).unwrap();
    let summary = field(&report, "summary");
    assert!((float_field(summary, "mean") - 5.0).abs() < 1e-12);
    assert!((float_field(summary, "median") - 5.0).abs() < 1e-12);
    assert!((float_field(summary, "iqr")).abs() < 1e-12);
    // four observations, so the sample variance is defined and is genuinely zero
    assert!((float_field(summary, "sd")).abs() < 1e-12);
    assert!((float_field(summary, "variance")).abs() < 1e-12);
    // zero spread is a measured result here, so it is not disclosed as absent
    let Value::List(clues) = field(&report, "clues") else {
        panic!("clues should be a List");
    };
    assert!(
        !clues
            .iter()
            .any(|clue| field(clue, "id").as_str() == Some("single_observation")),
        "four observations is not the single-observation case"
    );
}

/// Helper for the design tests: a table whose batch/group overlap is varied.
fn design_table(rows: &[(&str, &str, &str)]) -> Value {
    Value::Table(Table::new(
        vec!["subject".into(), "group".into(), "batch".into()],
        rows.iter()
            .map(|(subject, group, batch)| {
                vec![
                    Value::Str((*subject).into()),
                    Value::Str((*group).into()),
                    Value::Str((*batch).into()),
                ]
            })
            .collect(),
    ))
}

fn design_issue_ids(report: &Value) -> Vec<String> {
    let Value::List(issues) = field(report, "issues") else {
        panic!("issues should be a List");
    };
    issues
        .iter()
        .filter_map(|entry| field(entry, "id").as_str().map(str::to_string))
        .collect()
}

fn design_options() -> Value {
    Value::Record(
        RecordMap::from([
            ("subject_column".into(), Value::Str("subject".into())),
            ("group_column".into(), Value::Str("group".into())),
            ("batch_column".into(), Value::Str("batch".into())),
        ])
        .into(),
    )
}

/// The highest-stakes rule in the package: when every batch holds exactly one
/// group, no analysis of this table can separate the two effects. It has to be
/// blocking rather than advisory, because proceeding produces a number that
/// looks like a group effect and is not one.
#[test]
fn design_check_blocks_when_every_batch_contains_a_single_group() {
    let report = call_stats_builtin(
        "stats_design_check",
        vec![
            design_table(&[
                ("s1", "control", "run1"),
                ("s2", "control", "run1"),
                ("s3", "drug", "run2"),
                ("s4", "drug", "run2"),
            ]),
            design_options(),
        ],
    )
    .unwrap();

    let Value::List(issues) = field(&report, "issues") else {
        panic!("issues should be a List");
    };
    let confounding = issues
        .iter()
        .find(|entry| field(entry, "id").as_str() == Some("batch_group_confounding"))
        .expect("complete batch/group confounding should be reported");
    assert_eq!(field(confounding, "level"), &Value::Str("blocking".into()));
    assert_eq!(field(confounding, "is_diagnosis"), &Value::Bool(false));
    assert_eq!(
        field(&report, "independence_established"),
        &Value::Bool(false)
    );
}

/// The companion the confounding rule needs: a rule that fires on every table
/// is worth nothing. One shared batch is enough to make the effects separable,
/// and the check must then stay quiet.
#[test]
fn design_check_stays_quiet_when_a_batch_spans_both_groups() {
    let report = call_stats_builtin(
        "stats_design_check",
        vec![
            design_table(&[
                ("s1", "control", "run1"),
                ("s2", "drug", "run1"),
                ("s3", "control", "run2"),
                ("s4", "drug", "run2"),
                ("s5", "control", "run2"),
                ("s6", "drug", "run1"),
            ]),
            design_options(),
        ],
    )
    .unwrap();

    assert!(
        !design_issue_ids(&report).contains(&"batch_group_confounding".to_string()),
        "batches that span both groups are not confounded: {:?}",
        design_issue_ids(&report)
    );
}

/// Repeated subject IDs mean the rows are not independent, which changes which
/// analyses are admissible rather than merely which are advisable.
#[test]
fn design_check_counts_repeated_experimental_units() {
    let report = call_stats_builtin(
        "stats_design_check",
        vec![
            design_table(&[
                ("s1", "control", "run1"),
                ("s1", "control", "run2"),
                ("s2", "drug", "run1"),
                ("s3", "drug", "run2"),
            ]),
            design_options(),
        ],
    )
    .unwrap();

    assert_eq!(field(&report, "repeated_subjects"), &Value::Int(1));
    assert_eq!(field(&report, "unique_subjects"), &Value::Int(3));
    assert!(design_issue_ids(&report).contains(&"repeated_experimental_units".to_string()));
}

/// The decision map exists to narrow a choice without making it. If it ever
/// starts reporting a selection, the guarantee its documentation rests on is
/// gone.
#[test]
fn decision_map_offers_paths_without_choosing_one() {
    let map = call_stats_builtin("stats_decision_map", vec![]).unwrap();
    assert_eq!(field(&map, "automatic_choice"), &Value::Bool(false));
    let Value::List(paths) = field(&map, "paths") else {
        panic!("paths should be a List");
    };
    assert!(paths.len() >= 4, "expected several centre/spread paths");
    for path in paths.iter() {
        for required in ["question", "centre", "spread", "scale", "uncertainty"] {
            assert!(
                matches!(field(path, required), Value::Str(text) if !text.is_empty()),
                "every path needs a non-empty {required}"
            );
        }
    }
}

/// Documents where the confounding rule stops. It fires only on *complete*
/// confounding -- every batch holding one group. A table where one batch spans
/// both groups and another holds only one is partially confounded: the group
/// effect is still estimable, from the overlapping batch alone, so the rule
/// stays quiet. That is a real boundary and not an oversight, but it is also
/// the case a reader is most likely to assume is covered, so it is pinned here
/// rather than left to inference.
#[test]
fn design_check_treats_partial_batch_overlap_as_estimable() {
    let report = call_stats_builtin(
        "stats_design_check",
        vec![
            design_table(&[
                ("s1", "control", "run1"),
                ("s2", "drug", "run1"),
                ("s3", "drug", "run2"),
                ("s4", "drug", "run2"),
            ]),
            design_options(),
        ],
    )
    .unwrap();

    assert!(
        !design_issue_ids(&report).contains(&"batch_group_confounding".to_string()),
        "run1 spans both groups, so the group effect is identified: {:?}",
        design_issue_ids(&report)
    );
}

/// Every panel in a `fixed` facet is drawn against one domain, which is the
/// whole reason to facet rather than compose separate plots. `plot_grid` lays
/// out independently rendered figures and cannot do this.
#[test]
fn a_fixed_facet_shares_one_scale_across_panels() {
    // Two groups whose counts differ by an order of magnitude. On a shared
    // scale the small group's bars stay small; on a free scale it fills its
    // own panel and the comparison is lost.
    let mut values = Vec::new();
    let mut labels = Vec::new();
    for index in 0..400 {
        values.push(f64::from(index % 20));
        labels.push("big");
    }
    for index in 0..40 {
        values.push(f64::from(index % 20));
        labels.push("small");
    }

    let render = |scales: &str| -> String {
        let options = Value::Record(
            RecordMap::from([
                ("bins".to_string(), Value::Int(10)),
                ("scales".to_string(), Value::Str(scales.into())),
                ("columns".to_string(), Value::Int(2)),
            ])
            .into(),
        );
        let result = call_stats_builtin(
            "stats_facet_plot",
            vec![numbers(&values), strings(&labels), options],
        )
        .expect("facet plot failed");
        match result {
            Value::Str(svg) => svg.to_string(),
            other => panic!("expected Str, got {other:?}"),
        }
    };

    let fixed = render("fixed");
    let free = render("free_y");
    assert!(fixed.contains("<svg"), "fixed facet produced no SVG");

    // Two panels, so two facet strips.
    assert_eq!(
        fixed.matches("fill=\"#d5d5d5\"").count(),
        2,
        "expected one strip per panel"
    );

    // Under a shared scale only the leftmost panel is labelled, so the y ticks
    // appear once. Freeing the scale gives the second panel its own.
    let count_y_ticks = |svg: &str| svg.matches("text-anchor=\"end\"").count();
    assert!(
        count_y_ticks(&free) > count_y_ticks(&fixed),
        "free_y should label more axes than fixed ({} vs {})",
        count_y_ticks(&free),
        count_y_ticks(&fixed)
    );
    assert_ne!(fixed, free, "scales option had no effect on the output");
}

#[test]
fn a_facet_reports_its_panels_and_rejects_a_bad_scale() {
    let values = numbers(&[1.0, 2.0, 3.0, 4.0]);
    let labels = strings(&["a", "a", "b", "b"]);
    let ascii = Value::Record(
        RecordMap::from([("format".to_string(), Value::Str("ascii".into()))])
            .into(),
    );
    let result = call_stats_builtin(
        "stats_facet_plot",
        vec![values.clone(), labels.clone(), ascii],
    )
    .expect("ascii facet failed");
    let Value::Str(text) = result else {
        panic!("expected Str");
    };
    assert!(text.contains("a n=2"), "missing panel a: {text}");
    assert!(text.contains("b n=2"), "missing panel b: {text}");
    assert!(text.contains("2 panels"), "missing panel count: {text}");

    let bad = Value::Record(
        RecordMap::from([("scales".to_string(), Value::Str("sideways".into()))])
            .into(),
    );
    let error = call_stats_builtin("stats_facet_plot", vec![values, labels, bad])
        .expect_err("an unknown scales option should be rejected");
    assert!(
        format!("{error}").contains("scales"),
        "error should name the option: {error}"
    );
}

#[test]
fn facet_histogram_can_reproduce_ldahist_density_panels() {
    let options = Value::Record(
        RecordMap::from([
            ("histogram_scale".into(), Value::Str("density".into())),
            ("bin_width".into(), Value::Float(0.5)),
            ("bin_origin".into(), Value::Float(-0.0005)),
            ("columns".into(), Value::Int(1)),
            ("strip_position".into(), Value::Str("below".into())),
            ("strip_prefix".into(), Value::Str("group ".into())),
            ("strip_band".into(), Value::Bool(false)),
            ("axes".into(), Value::Str("all".into())),
            ("bar_fill".into(), Value::Str("#00FFFF".into())),
            ("bar_stroke".into(), Value::Str("#000000".into())),
            ("y_breaks".into(), numbers(&[0.0, 0.2, 0.4])),
            ("y_labels".into(), strings(&["0.0", "0.2", "0.4"])),
            ("title".into(), Value::Str(String::new())),
            ("note".into(), Value::Bool(false)),
        ])
        .into(),
    );
    let result = call_stats_builtin(
        "stats_facet_plot",
        vec![
            numbers(&[-1.1, -0.8, -0.2, 0.4, 0.9, 1.3]),
            strings(&["1", "1", "2", "2", "3", "3"]),
            options,
        ],
    )
    .expect("source-style histogram failed");
    let Value::Str(svg) = result else {
        panic!("expected SVG string")
    };
    assert!(svg.contains("group 1") && svg.contains("group 2") && svg.contains("group 3"));
    assert!(svg.contains("fill=\"#00FFFF\" stroke=\"#000000\""));
    assert!(svg.contains(">0.0</text>") && svg.contains(">0.4</text>"));
    assert!(!svg.contains("fill=\"#d5d5d5\""));
}

#[test]
fn grouped_relationship_can_draw_open_points_with_right_hand_labels() {
    let options = Value::Record(
        RecordMap::from([
            ("group".into(), strings(&["1", "2", "3"])),
            ("labels".into(), strings(&["1", "2", "3"])),
            ("fit".into(), Value::Bool(false)),
            ("legend".into(), Value::Bool(false)),
            ("note".into(), Value::Bool(false)),
            ("point_style".into(), Value::Str("open".into())),
            ("point_color".into(), Value::Str("#000000".into())),
            ("label_color".into(), Value::Str("#FF0000".into())),
            ("title".into(), Value::Str(String::new())),
        ])
        .into(),
    );
    let result = call_stats_builtin(
        "stats_relationship_plot",
        vec![
            numbers(&[-1.0, 0.0, 1.0]),
            numbers(&[1.0, 0.0, -1.0]),
            options,
        ],
    )
    .expect("labelled relationship plot failed");
    let Value::Str(svg) = result else {
        panic!("expected SVG string")
    };
    assert_eq!(
        svg.matches("fill=\"#FFFFFF\" stroke=\"#000000\"").count(),
        3
    );
    assert_eq!(svg.matches("fill=\"#FF0000\"").count(), 3);
    assert!(!svg.contains(">group</text>") && !svg.contains("Relationship by group"));
}
