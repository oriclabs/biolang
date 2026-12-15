use bl_core::value::RecordMap;
use bl_core::value::{Table, Value};
use bl_runtime::plot::{call_plot_builtin, is_plot_builtin, plot_builtin_list};
use serde_json::{json, Value as Json};

fn value(j: Json) -> Value {
    match j {
        Json::Null => Value::Nil,
        Json::Bool(b) => Value::Bool(b),
        Json::Number(n) => Value::Float(n.as_f64().unwrap()),
        Json::String(s) => Value::Str(s),
        Json::Array(a) => Value::List(a.into_iter().map(value).collect::<Vec<_>>().into()),
        Json::Object(o) => Value::Record(
            o.into_iter()
                .map(|(k, v)| (k, value(v)))
                .collect::<RecordMap>()
                .into(),
        ),
    }
}
fn table() -> Value {
    Value::Table(Table::new(
        vec![
            "dose".into(),
            "response".into(),
            "batch".into(),
            "arm".into(),
        ],
        (0..21)
            .map(|i| {
                vec![
                    value(json!(i + 1)),
                    value(json!(i % 7 + 2)),
                    value(json!(format!("batch-{}", i % 7))),
                    value(json!(format!("arm-{}", i % 3))),
                ]
            })
            .collect(),
    ))
}
fn run(o: Json) -> Value {
    call_plot_builtin("layered_plot", vec![table(), value(o)]).unwrap()
}
fn svg(o: Json) -> String {
    match run(o) {
        Value::Str(s) => s,
        _ => panic!("expected SVG"),
    }
}
fn field<'a>(v: &'a Value, key: &str) -> &'a Value {
    match v {
        Value::Record(r) => &r[key],
        _ => panic!("expected record"),
    }
}
fn items(v: &Value) -> &[Value] {
    match v {
        Value::List(v) => v,
        _ => panic!("expected list"),
    }
}

#[test]
fn registration_and_bare_axes_and_points() {
    assert!(is_plot_builtin("layered_plot"));
    assert!(plot_builtin_list()
        .iter()
        .any(|(name, _)| *name == "layered_plot"));
    assert!(!svg(json!({})).contains("<circle"));
    assert!(!svg(json!({"x":"dose","y":"response","layers":[]})).contains("<circle"));
    assert_eq!(
        svg(json!({"x":"dose","y":"response"}))
            .matches("<circle")
            .count(),
        21
    );
}
#[test]
fn unrelated_columns_and_seven_categories() {
    let out = svg(json!({"x":"dose","y":"response","color_by":"batch"}));
    for i in 0..7 {
        assert!(out.contains(&format!(">batch-{i}</text>")));
    }
    assert!(!out.contains("Portal"));
    let d = run(json!({"x":"batch","y":"response","layers":[{"geom":"boxplot"}],"format":"data"}));
    let layer = &items(field(&items(field(&d, "panels"))[0], "layers"))[0];
    assert_eq!(items(field(layer, "groups")).len(), 7);
}
#[test]
fn inherited_mapping_fixed_override_and_layer_order() {
    let out = svg(
        json!({"x":"batch","y":"response","color_by":"batch","legend":false,
        "layers":[{"geom":"jitter","alpha":0.2},{"geom":"boxplot","color":"black","fill":"none"}]}),
    );
    let summary = out.split("data-layer='summary'").nth(1).unwrap();
    assert!(out.find("data-layer='observations'") < out.find("data-layer='summary'"));
    assert!(summary.contains("stroke='black'"));
    assert!(summary.contains("fill='none'"));
    assert!(out.contains("opacity='0.2'"));
}
#[test]
fn facets_group_independently_in_multiple_columns() {
    let o = json!({"x":"batch","y":"response","facet_by":"arm","facet_columns":2,"layers":[{"geom":"boxplot"}],"format":"data"});
    let d = run(o.clone());
    assert_eq!(items(field(&d, "panels")).len(), 3);
    for p in items(field(&d, "panels")) {
        for g in items(field(&items(field(p, "layers"))[0], "groups")) {
            assert_eq!(field(g, "n"), &Value::Int(1));
        }
    }
    let mut o = o;
    o["format"] = json!("svg");
    let out = svg(o);
    assert!(out.contains("data-panel='arm-2'"));
    assert_eq!(out.matches("overflow='hidden'").count(), 3);
}
#[test]
fn shape_and_colour_have_separate_legends() {
    let out = svg(json!({"x":"dose","y":"response","shape_by":"arm","color_by":"batch"}));
    assert!(out.contains(">arm</text>"));
    assert!(out.contains(">batch</text>"));
    assert!(out.contains("<path d='M"));
}
#[test]
fn unknown_or_duplicate_levels_do_not_silently_merge_groups() {
    for o in [
        json!({"x":"batch","y":"response","x_levels":["batch-0"]}),
        json!({"x":"batch","y":"response","color_by":"batch","color_levels":["a","a"]}),
    ] {
        assert!(call_plot_builtin("layered_plot", vec![table(), value(o)]).is_err());
    }
}
#[test]
fn rejects_invalid_options_and_ambiguous_summary_mapping() {
    for o in [
        json!({"x":"absent","y":"response"}),
        json!({"x":"dose"}),
        json!({"x":"dose","y":"response","layers":[{"geom":"bogus"}]}),
        json!({"x":"dose","y":"response","layers":[{"geom":"boxplot"}]}),
        json!({"x":"dose","y":"response","alpha":2}),
        json!({"x":"dose","y":"response","width":1}),
        json!({"x":"dose","y":"response","palette":[]}),
        json!({"x":"dose","y":"response","x_scale":"log10","x_breaks":[0]}),
        json!({"x":"batch","y":"response","layers":[{"geom":"violin","bandwidth":0}]}),
        json!({"x":"batch","y":"response","layers":[{"geom":"boxplot","color_by":"arm"}]}),
    ] {
        assert!(
            call_plot_builtin("layered_plot", vec![table(), value(o.clone())]).is_err(),
            "{o}"
        );
    }
}
#[test]
fn missing_and_nonpositive_log_values_are_counted_without_imputation() {
    let t = Value::Table(Table::new(
        vec!["a".into(), "b".into()],
        vec![
            vec![value(json!(0)), value(json!(1))],
            vec![value(json!(2)), Value::Nil],
            vec![value(json!(3)), value(json!(4))],
        ],
    ));
    let d = call_plot_builtin(
        "layered_plot",
        vec![
            t,
            value(json!({"x":"a","y":"b","x_scale":"log10","format":"data"})),
        ],
    )
    .unwrap();
    let layer = &items(field(&items(field(&d, "panels"))[0], "layers"))[0];
    assert_eq!(field(layer, "dropped"), &Value::Int(2));
    assert_eq!(items(field(layer, "points")).len(), 1);
    assert_eq!(
        field(&items(field(layer, "points"))[0], "source_row"),
        &Value::Int(2)
    );
}
#[test]
fn empty_and_singleton_groups_and_missing_categories_are_safe() {
    let t = Value::Table(Table::new(
        vec!["a".into(), "b".into()],
        vec![vec![Value::Nil, value(json!(5))]],
    ));
    let out=call_plot_builtin("layered_plot",vec![t,value(json!({"x":"a","x_type":"categorical","x_levels":["","empty"],"missing_label":"","y":"b","layers":[{"geom":"violin"},{"geom":"boxplot"}]}))]).unwrap();
    assert!(!out.as_str().unwrap().contains("NaN"));
    let t = Value::Table(Table::new(vec!["a".into(), "b".into()], vec![]));
    assert!(call_plot_builtin("layered_plot", vec![t, value(json!({"x":"a","y":"b"}))]).is_ok());
}
#[test]
fn violin_geometry_and_jitter_are_deterministic() {
    let o = json!({"x":"batch","y":"response","layers":[{"geom":"jitter","jitter_height":0.4},{"geom":"violin","density_points":32}]});
    assert_eq!(svg(o.clone()), svg(o));
    let d = run(
        json!({"x":"batch","y":"response","layers":[{"geom":"violin","density_points":32}],"format":"data"}),
    );
    for g in items(field(
        &items(field(&items(field(&d, "panels"))[0], "layers"))[0],
        "groups",
    )) {
        assert!(field(g, "bandwidth").as_float().unwrap() > 0.);
        match field(g, "data") {
            Value::Table(t) => assert_eq!(t.num_rows(), 32),
            _ => panic!("density table"),
        }
    }
}
#[test]
fn labels_are_escaped_and_external_paints_rejected() {
    let out = svg(json!({"x":"dose","y":"response","title":"<&'\"script>"}));
    assert!(out.contains("&lt;&amp;&apos;&quot;script&gt;"));
    assert!(call_plot_builtin(
        "layered_plot",
        vec![
            table(),
            value(json!({"x":"dose","y":"response","color":"url(https://example.com/a)"}))
        ]
    )
    .is_err());
    assert!(call_plot_builtin(
        "layered_plot",
        vec![
            table(),
            value(json!({"x":"dose","y":"response","color":"' onload='"}))
        ]
    )
    .is_err());
}
#[test]
fn spec_roundtrip_grid_and_record_convenience() {
    let expected = svg(json!({"x":"dose","y":"response"}));
    let spec = run(json!({"x":"dose","y":"response","format":"spec"}));
    let rendered = call_plot_builtin("render_plot", vec![spec.clone()]).unwrap();
    assert_eq!(rendered.as_str().unwrap(), expected);
    let out = call_plot_builtin("plot_grid", vec![Value::List(vec![spec].into())]).unwrap();
    assert!(out.as_str().unwrap().contains("<circle"));
    let Value::Record(mut o) = value(json!({"x":"dose","y":"response"})) else {
        unreachable!()
    };
    std::sync::Arc::make_mut(&mut o).insert("data".into(), table());
    assert_eq!(
        call_plot_builtin("layered_plot", vec![Value::Record(o)])
            .unwrap()
            .as_str()
            .unwrap(),
        expected
    );
}
#[test]
fn custom_canvas_margins_ticks_and_hidden_grids() {
    let out = svg(
        json!({"x":"dose","y":"response","width":900,"height":500,"margin":{"left":70,"right":20,"top":10,"bottom":60},"x_breaks":[1,7,21],"vertical_grid":false,"horizontal_grid":false,"theme":"bw"}),
    );
    assert!(out.contains("viewBox=\"0 0 900 500\""));
    assert!(out.contains("x='70' y='10' width='810' height='430'"));
    assert!(!out.contains("stroke='#EBEBEB'"));
    assert!(out.contains(">21</text>"));
}
#[cfg(feature = "native")]
#[test]
fn native_exports_render_specs() {
    let dir = tempfile::tempdir().unwrap();
    let spec = run(json!({"x":"dose","y":"response","format":"spec"}));
    for (name, ext) in [("save_svg", "svg"), ("save_png", "png")] {
        let path = dir.path().join(format!("layers.{ext}"));
        call_plot_builtin(
            name,
            vec![spec.clone(), Value::Str(path.to_string_lossy().into())],
        )
        .unwrap();
        assert!(std::fs::metadata(path).unwrap().len() > 100);
    }
}
#[test]
fn a_log_y_axis_places_points_by_their_power_of_ten() {
    let t = Value::Table(Table::new(
        vec!["mean".into(), "dispersion".into()],
        vec![
            vec![value(json!(10)), value(json!(1e-8))],
            vec![value(json!(1000)), value(json!(0.01))],
            vec![value(json!(100)), value(json!(0))],
        ],
    ));
    let o =
        json!({"x":"mean","y":"dispersion","x_scale":"log10","y_scale":"log10","format":"data"});
    let d = call_plot_builtin("layered_plot", vec![t.clone(), value(o)]).unwrap();
    let layer = &items(field(&items(field(&d, "panels"))[0], "layers"))[0];
    // A dispersion of 0 has no place on a log axis: it is left out and counted.
    assert_eq!(field(layer, "dropped"), &Value::Int(1));
    let ys: Vec<f64> = items(field(layer, "points"))
        .iter()
        .map(|p| field(p, "y").as_float().unwrap())
        .collect();
    assert_eq!(ys, vec![-8.0, -2.0]);
    let svg = call_plot_builtin(
        "layered_plot",
        vec![
            t.clone(),
            value(json!({"x":"mean","y":"dispersion","x_scale":"log10","y_scale":"log10"})),
        ],
    )
    .unwrap();
    let text = svg.as_str().unwrap();
    // Ticks at whole powers of ten, all written short once one must be.
    assert!(
        text.contains(">1e-8<") && text.contains(">1e-2<") && text.contains(">1e-6<"),
        "{text}"
    );
    assert!(!text.contains(">0.01<"), "{text}");
    assert!(!text.contains("0.010000000000000002"));
    for o in [
        json!({"x":"mean","y":"dispersion","y_scale":"ln"}),
        json!({"x":"mean","y":"dispersion","y_scale":"log10","layers":[{"geom":"boxplot"}],"x_type":"categorical"}),
    ] {
        assert!(
            call_plot_builtin("layered_plot", vec![t.clone(), value(o.clone())]).is_err(),
            "{o}"
        );
    }
}

#[test]
fn squish_draws_values_beyond_the_limits_at_the_edge() {
    let t = Value::Table(Table::new(
        vec!["mean".into(), "change".into()],
        vec![
            vec![value(json!(10)), value(json!(0.5))],
            vec![value(json!(100)), value(json!(3))],
            vec![value(json!(1000)), value(json!(-5))],
        ],
    ));
    let ys = |oob: &str| -> Vec<f64> {
        let d = call_plot_builtin(
            "layered_plot",
            vec![
                t.clone(),
                value(json!({"x":"mean","y":"change","x_scale":"log10","y_limits":[-2,2],"oob":oob,"format":"data"})),
            ],
        )
        .unwrap();
        let layer = &items(field(&items(field(&d, "panels"))[0], "layers"))[0];
        items(field(layer, "points"))
            .iter()
            .map(|p| field(p, "y").as_float().unwrap())
            .collect()
    };
    assert_eq!(ys("squish"), vec![0.5, 2.0, -2.0]);
    assert_eq!(ys("clip"), vec![0.5, 3.0, -5.0]);
    assert!(call_plot_builtin(
        "layered_plot",
        vec![t, value(json!({"x":"mean","y":"change","oob":"censor"}))]
    )
    .is_err());
}

#[test]
fn an_abline_runs_corner_to_corner_on_equal_log_axes() {
    let t = Value::Table(Table::new(
        vec!["mean".into(), "variance".into()],
        vec![
            vec![value(json!(10)), value(json!(30))],
            vec![value(json!(1000)), value(json!(90000))],
        ],
    ));
    let draw = |layer: Json| {
        call_plot_builtin(
            "layered_plot",
            vec![
                t.clone(),
                value(
                    json!({"x":"mean","y":"variance","x_scale":"log10","y_scale":"log10",
                    "x_limits":[1,1e9],"y_limits":[1,1e9],
                    "layers":[{"geom":"point"}, layer]}),
                ),
            ],
        )
    };
    let Value::Str(svg) =
        draw(json!({"geom":"abline","intercept":0,"slope":1,"color":"red"})).unwrap()
    else {
        panic!("expected SVG")
    };
    let at = svg.find("stroke='red'").expect("the red line");
    let start = svg[..at].rfind("<line").unwrap();
    let number = |key: &str| -> f64 {
        let i = svg[start..at].find(&format!("{key}='")).unwrap() + start + key.len() + 2;
        svg[i..i + svg[i..].find('\'').unwrap()].parse().unwrap()
    };
    // y = x: the line rises left to right, from the panel's lower left
    // corner to its upper right one, so it climbs exactly as far as the panel is high.
    let (x1, y1, x2, y2) = (number("x1"), number("y1"), number("x2"), number("y2"));
    assert!(x2 > x1 && y1 > y2, "{x1} {y1} {x2} {y2}");
    let Value::Str(shifted) =
        draw(json!({"geom":"abline","intercept":1,"slope":1,"color":"red"})).unwrap()
    else {
        panic!("expected SVG")
    };
    assert_ne!(shifted, svg);
    assert!(draw(json!({"geom":"abline","color_by":"mean"})).is_err());
    assert!(draw(json!({"geom":"abline","slope":"steep"})).is_err());
}

#[test]
fn expand_widens_given_limits_as_ggplot_does() {
    let x_domain = |extra: Json| -> Vec<f64> {
        let mut o =
            json!({"x":"dose","y":"response","x_scale":"log10","x_limits":[1,1e9],"format":"data"});
        o.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let d = call_plot_builtin("layered_plot", vec![table(), value(o)]).unwrap();
        items(field(&d, "x_domain"))
            .iter()
            .map(|v| v.as_float().unwrap())
            .collect()
    };
    // Exact without expand, as before; 5% wider on each side with it.
    assert_eq!(x_domain(json!({})), vec![0.0, 9.0]);
    let wide = x_domain(json!({"expand": 0.05}));
    assert!(
        (wide[0] + 0.45).abs() < 1e-12 && (wide[1] - 9.45).abs() < 1e-12,
        "{wide:?}"
    );
}

fn samples() -> Value {
    let rows = [
        ("a", 2.0, "g1"),
        ("a", 3.0, "g2"),
        ("b", -1.0, "g1"),
        ("c", 125.130950, "g2"),
    ];
    Value::Table(Table::new(
        vec!["sample".into(), "reads".into(), "antibody".into()],
        rows.iter()
            .map(|(s, r, a)| vec![value(json!(s)), value(json!(r)), value(json!(a))])
            .collect(),
    ))
}
fn bars(o: Json) -> Result<Value, String> {
    let mut all = json!({"x":"sample","y":"reads"});
    all.as_object_mut()
        .unwrap()
        .extend(o.as_object().unwrap().clone());
    call_plot_builtin("layered_plot", vec![samples(), value(all)]).map_err(|e| e.to_string())
}
fn bars_svg(o: Json) -> String {
    match bars(o).unwrap() {
        Value::Str(s) => s,
        _ => panic!("expected SVG"),
    }
}

#[test]
fn col_bars_stack_from_zero_as_ggplot_does() {
    let d = bars(json!({"format":"data","layers":[{"geom":"col","fill_by":"antibody"}]})).unwrap();
    let layer = &items(field(&items(field(&d, "panels"))[0], "layers"))[0];
    let got: Vec<(f64, f64, f64)> = items(field(layer, "bars"))
        .iter()
        .map(|b| {
            let n = |k| field(b, k).as_float().unwrap();
            (n("x"), n("ymin"), n("ymax"))
        })
        .collect();
    // In a, the last group of the legend at the bottom: g2 from 0 to 3, then g1
    // from 3 to 5. A negative value hangs down from zero.
    assert_eq!(
        got,
        vec![
            (0., 0., 3.),
            (0., 3., 5.),
            (1., 0., -1.),
            (2., 0., 125.13095)
        ]
    );
    // The scale reaches the stacks and zero, padded by 5% on each side.
    let y: Vec<f64> = items(field(&d, "y_domain"))
        .iter()
        .map(|v| v.as_float().unwrap())
        .collect();
    let span = 125.13095 + 1.;
    assert!(
        (y[0] - (-1. - 0.05 * span)).abs() < 1e-9
            && (y[1] - (125.13095 + 0.05 * span)).abs() < 1e-9,
        "{y:?}"
    );
    // Bars need categories and a linear axis.
    assert!(bars(json!({"layers":[{"geom":"col"}],"y_scale":"log10"})).is_err());
    assert!(call_plot_builtin(
        "layered_plot",
        vec![
            table(),
            value(
                json!({"x":"dose","y":"response","x_type":"continuous","layers":[{"geom":"col"}]})
            )
        ]
    )
    .is_err());
}

#[test]
fn breaks_follow_ggplots_extended_algorithm() {
    // ggplot puts 0, 40, 80, 120 under bars of 0 to 125, where evenly nice steps
    // would give 0, 50, 100.
    let svg = bars_svg(json!({"layers":[{"geom":"col"}]}));
    for label in [">0<", ">40<", ">80<", ">120<"] {
        assert!(svg.contains(label), "missing {label}");
    }
    assert!(!svg.contains(">50<") && !svg.contains(">100<"));
}

#[test]
fn hline_and_vline_cross_the_panel_dashed_and_count_in_the_range() {
    let d = bars(
        json!({"format":"data","layers":[{"geom":"col"},{"geom":"hline","yintercept":[200]}]}),
    )
    .unwrap();
    let top = items(field(&d, "y_domain"))[1].as_float().unwrap();
    assert!(top > 200., "the line at 200 is inside the scale: {top}");
    let svg = bars_svg(
        json!({"layers":[{"geom":"col"},{"geom":"hline","yintercept":20,"linetype":"dashed","linewidth":1.5}]}),
    );
    assert!(
        svg.contains("stroke-dasharray='6,6'"),
        "dashes four line widths long"
    );
    assert!(svg.contains("data-layer='reference'"));
    let vertical = call_plot_builtin(
        "layered_plot",
        vec![table(), value(json!({"x":"dose","y":"response","layers":[{"geom":"point"},{"geom":"vline","xintercept":30,"linetype":"dotted"}]}))],
    )
    .unwrap();
    let Value::Str(vertical) = vertical else {
        panic!("expected SVG")
    };
    assert!(
        vertical.contains("stroke-dasharray='1.5,4.5'"),
        "ggplot's 0.5 mm line, 1.5 px, by default"
    );
    // One fixed colour, a value to cross at, a known line type, numeric x for a vline.
    assert!(
        bars(json!({"layers":[{"geom":"hline","yintercept":1,"color_by":"antibody"}]})).is_err()
    );
    assert!(bars(json!({"layers":[{"geom":"hline"}]})).is_err());
    assert!(bars(json!({"layers":[{"geom":"hline","yintercept":1,"linetype":"wavy"}]})).is_err());
    assert!(bars(json!({"layers":[{"geom":"vline","xintercept":1}]})).is_err());
}

#[test]
fn flip_lays_the_categories_up_the_left_side() {
    let upright = bars_svg(json!({"layers":[{"geom":"col"}]}));
    let flipped = bars_svg(json!({"flip":true,"layers":[{"geom":"col"}]}));
    let label = |svg: &str| {
        let at = svg.find(">a</text>").unwrap();
        let start = svg[..at].rfind("<text").unwrap();
        svg[start..at].to_string()
    };
    assert!(label(&upright).contains("text-anchor='middle'"));
    assert!(label(&flipped).contains("text-anchor='end'"));
    // The longest bar is wide when flipped and tall when not.
    let biggest = |svg: &str| -> (f64, f64) {
        svg.match_indices("<rect x=")
            .filter_map(|(i, _)| {
                let tag = &svg[i..i + svg[i..].find('>').unwrap()];
                let n = |k: &str| -> f64 {
                    let j = tag.find(&format!("{k}='")).unwrap() + k.len() + 2;
                    tag[j..j + tag[j..].find('\'').unwrap()].parse().unwrap()
                };
                tag.contains("fill='#595959'")
                    .then(|| (n("width"), n("height")))
            })
            .fold((0., 0.), |a, b| if b.0 * b.1 > a.0 * a.1 { b } else { a })
    };
    let (w, h) = biggest(&flipped);
    assert!(w > h, "{w} x {h}");
    let (w, h) = biggest(&upright);
    assert!(h > w, "{w} x {h}");
}

#[test]
fn titles_can_be_centred_and_legends_renamed() {
    let svg = bars_svg(
        json!({"title":"Total reads","title_align":"center","legend_title":"Antibody",
        "legend_title_align":"center","layers":[{"geom":"col","fill_by":"antibody"}]}),
    );
    let title = svg.find(">Total reads<").unwrap();
    assert!(svg[svg[..title].rfind("<text").unwrap()..title].contains("text-anchor='middle'"));
    assert!(svg.contains(">Antibody<") && !svg.contains(">antibody<"));
    let named = bars_svg(
        json!({"legend_title":{"antibody":"Target"},"layers":[{"geom":"col","fill_by":"antibody"}]}),
    );
    assert!(named.contains(">Target<"));
    assert!(bars(json!({"title":"t","title_align":"right"})).is_err());
}

#[test]
fn tick_labels_share_their_decimals_as_rs_do() {
    let t = Value::Table(Table::new(
        vec!["sample".into(), "nsc".into()],
        [("a", 1.46), ("b", 1.58), ("c", 1.39)]
            .iter()
            .map(|(s, v)| vec![value(json!(s)), value(json!(v))])
            .collect(),
    ));
    let Value::Str(svg) = call_plot_builtin(
        "layered_plot",
        vec![
            t,
            value(json!({"x":"sample","y":"nsc","layers":[{"geom":"col"}]})),
        ],
    )
    .unwrap() else {
        panic!("expected SVG")
    };
    for label in [">0.0<", ">0.5<", ">1.0<", ">1.5<"] {
        assert!(svg.contains(label), "missing {label}");
    }
    assert!(!svg.contains(">1<"));
}

fn peaks() -> Value {
    // Enrichment of three replicates, as lesson 02b of the peak course plots it.
    let mut rows = vec![];
    for (rep, values) in [
        ("rep1", vec![9.0_f64, 3.0, 6.0, 1.0]),
        ("rep2", vec![8.0, 2.0, 5.0]),
        ("rep3", vec![7.0, 4.0]),
    ] {
        let mut sorted = values.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        for v in values {
            let rank = sorted.iter().position(|s| *s == v).unwrap() + 1;
            let genotype = if rep == "rep3" { "cKO" } else { "WT" };
            rows.push(vec![
                value(json!(rep)),
                value(json!(rank)),
                value(json!(v)),
                value(json!(genotype)),
            ]);
        }
    }
    Value::Table(Table::new(
        vec![
            "reps".into(),
            "rank".into(),
            "enrichment".into(),
            "genotype".into(),
        ],
        rows,
    ))
}
fn peak_plot(o: Json) -> Result<Value, String> {
    call_plot_builtin("layered_plot", vec![peaks(), value(o)]).map_err(|e| e.to_string())
}
fn peak_svg(o: Json) -> String {
    match peak_plot(o).unwrap() {
        Value::Str(s) => s,
        _ => panic!("expected SVG"),
    }
}
fn layer_bars(d: &Value, layer: usize) -> Vec<(f64, f64, f64, f64)> {
    let panel = &items(field(d, "panels"))[0];
    items(field(&items(field(panel, "layers"))[layer], "bars"))
        .iter()
        .map(|b| {
            let n = |k| field(b, k).as_float().unwrap();
            (n("xmin"), n("xmax"), n("ymin"), n("ymax"))
        })
        .collect()
}

#[test]
fn line_layers_join_each_group_in_order_of_x() {
    let svg =
        peak_svg(json!({"x":"rank","y":"enrichment","color_by":"reps","layers":[{"geom":"line"}]}));
    let lines: Vec<&str> = svg.split("<polyline points='").skip(1).collect();
    assert_eq!(lines.len(), 3, "one line per replicate");
    for line in lines {
        let xs: Vec<f64> = line[..line.find('\'').unwrap()]
            .split(' ')
            .step_by(2)
            .map(|v| v.parse().unwrap())
            .collect();
        assert!(
            xs.windows(2).all(|w| w[0] < w[1]),
            "drawn left to right: {xs:?}"
        );
    }
    assert!(svg.contains("stroke-width='1.5'"), "ggplot's 0.5 mm line");
    assert!(svg.contains("fill='none'"));
}

#[test]
fn histograms_count_into_ggplots_bins_and_stack_the_groups() {
    let d = peak_plot(
        json!({"x":"enrichment","fill_by":"genotype","format":"data",
        "layers":[{"geom":"histogram","bins":9},{"geom":"vline","xintercept":4}]}),
    )
    .unwrap();
    let bars = layer_bars(&d, 0);
    // Values 1 to 9 in nine bins of width 1, the first centred on the smallest.
    assert_eq!(bars.len(), 9);
    assert!((bars[0].0 - 0.5).abs() < 1e-12 && (bars[0].1 - 1.5).abs() < 1e-12);
    // At 4 the cKO count stacks on the WT one... in level order cKO then WT,
    // so WT, the last, sits at the bottom as ggplot stacks it.
    let at_four: Vec<_> = bars.iter().filter(|b| b.0 < 4. && b.1 > 4.).collect();
    assert_eq!(at_four.len(), 1);
    assert_eq!((at_four[0].2, at_four[0].3), (0., 1.));
    // Each value lands in one bin; values on an edge go to the bin on the left.
    let total: f64 = bars.iter().map(|b| b.3 - b.2).sum();
    assert_eq!(total, 9.);
    let y_domain = items(field(&d, "y_domain"));
    assert!(
        y_domain[0].as_float().unwrap() < 0.,
        "counts start at zero, padded"
    );
    let svg = peak_svg(json!({"x":"enrichment","layers":[{"geom":"histogram"}]}));
    assert!(svg.contains(">count<"), "the y title is the count");
    assert!(svg.contains("fill='#595959'"), "ggplot's grey35 bars");
    // y is the count, not a column; a histogram needs numeric x.
    assert!(
        peak_plot(json!({"x":"enrichment","y":"rank","layers":[{"geom":"histogram"}]})).is_err()
    );
    assert!(peak_plot(json!({"x":"enrichment","layers":[{"geom":"point"}]})).is_err());
    assert!(peak_plot(json!({"x":"reps","layers":[{"geom":"histogram"}]})).is_err());
    assert!(peak_plot(json!({"x":"enrichment","layers":[{"geom":"histogram","bins":0}]})).is_err());
}

#[test]
fn bins_of_a_given_width_start_on_its_multiples() {
    let d = peak_plot(json!({"x":"enrichment","format":"data",
        "layers":[{"geom":"histogram","binwidth":2}]}))
    .unwrap();
    let bars = layer_bars(&d, 0);
    assert!((bars[0].0 - 1.).abs() < 1e-12, "first edge {:?}", bars[0]);
    assert_eq!(bars.iter().map(|b| b.3 - b.2).sum::<f64>(), 9.);
}

#[test]
fn repelled_labels_leave_their_points_and_each_other() {
    let t = Value::Table(Table::new(
        vec!["x".into(), "y".into(), "name".into()],
        [
            (0.0, 0.0, "first_sample"),
            (0.01, 0.0, "second_sample"),
            (5.0, 5.0, "far"),
        ]
        .iter()
        .map(|(x, y, n)| vec![value(json!(x)), value(json!(y)), value(json!(n))])
        .collect(),
    ));
    let o = json!({"x":"x","y":"y","layers":[{"geom":"point"},{"geom":"text","label":"name","repel":true}]});
    let Value::Str(svg) = call_plot_builtin("layered_plot", vec![t, value(o)]).unwrap() else {
        panic!("expected SVG")
    };
    let place = |name: &str| {
        let end = svg.find(&format!(">{name}</text>")).unwrap();
        let tag = &svg[svg[..end].rfind("<text").unwrap()..end];
        let n = |k: &str| {
            let at = tag.find(&format!("{k}='")).unwrap() + k.len() + 2;
            tag[at..at + tag[at..].find('\'').unwrap()]
                .parse::<f64>()
                .unwrap()
        };
        (n("x"), n("y"))
    };
    let (a, b) = (place("first_sample"), place("second_sample"));
    assert!(
        (a.1 - b.1).abs() >= 15.3,
        "the two labels do not overlap: {a:?} {b:?}"
    );
    let points: Vec<&str> = svg.split("<circle").skip(1).collect();
    assert_eq!(points.len(), 3);
    assert!(peak_plot(json!({"x":"rank","y":"enrichment","layers":[{"geom":"text"}]})).is_err());
}

#[test]
fn each_axis_can_widen_by_a_share_and_an_amount() {
    let d = peak_plot(json!({"x":"rank","y":"enrichment","x_expand":[0.3, 0.3],"format":"data"}))
        .unwrap();
    let x = items(field(&d, "x_domain"));
    // Ranks 1 to 4: 0.3 of the range and 0.3 more on each side.
    assert!((x[0].as_float().unwrap() - (1. - 0.9 - 0.3)).abs() < 1e-12);
    assert!((x[1].as_float().unwrap() - (4. + 0.9 + 0.3)).abs() < 1e-12);
    let y = items(field(&d, "y_domain"));
    assert!(
        (y[0].as_float().unwrap() - (1. - 0.4)).abs() < 1e-12,
        "y keeps 0.05"
    );
    assert!(peak_plot(json!({"x":"rank","y":"enrichment","x_expand":[0.3]})).is_err());
    let svg = peak_svg(json!({"x":"rank","y":"enrichment","tick_size":15}));
    assert!(svg.contains("font-size='15' fill='#4D4D4D'"));
}

#[test]
fn groups_come_in_rs_order_whatever_their_case() {
    let d = peak_plot(json!({"x":"rank","y":"enrichment","color_by":"genotype","format":"data"}))
        .unwrap();
    let Value::Str(svg) =
        peak_plot(json!({"x":"rank","y":"enrichment","color_by":"genotype"})).unwrap()
    else {
        panic!("expected SVG")
    };
    // cKO before WT, as R's factor() and so ggplot order them.
    assert!(svg.find(">cKO<").unwrap() < svg.find(">WT<").unwrap());
    assert!(matches!(d, Value::Record(_)));
}

#[test]
fn a_line_coloured_by_a_number_is_drawn_in_pieces() {
    let pieces = |o: Json| svg(o).matches("<line x1=").count();
    let plain = pieces(json!({"x":"dose","y":"response","layers":[{"geom":"line"}]}));
    let coloured =
        pieces(json!({"x":"dose","y":"response","color_by":"dose","layers":[{"geom":"line"}]}));
    // 21 rows make 20 pieces, each in the colour of its first row.
    assert_eq!(coloured - plain, 20);
}

#[test]
fn numbers_as_categories_come_in_numeric_order() {
    let out = svg(json!({"x":"dose","y":"response","x_type":"categorical"}));
    // The numbers are floats here, written 2 or 2.0.
    let at = |label: &str| {
        out.find(&format!(">{label}<"))
            .or_else(|| out.find(&format!(">{label}.0<")))
            .unwrap()
    };
    assert!(at("2") < at("10"), "1, 2, ..., 10 as factor() orders them");
}

#[test]
fn bar_layers_count_and_stack_their_rows() {
    let d = run(json!({"x":"arm","fill_by":"batch","layers":[{"geom":"bar"}],"format":"data"}));
    let panel = &items(field(&d, "panels"))[0];
    let bars = items(field(&items(field(panel, "layers"))[0], "bars"));
    // Each arm has 7 rows, one of each batch: 7 bars of 1 stacked to 7.
    assert_eq!(bars.len(), 21);
    let top = bars
        .iter()
        .map(|b| match field(b, "ymax") {
            Value::Float(v) => *v,
            _ => panic!("expected a number"),
        })
        .fold(0., f64::max);
    assert_eq!(top, 7.);
    assert!(svg(json!({"x":"arm","layers":[{"geom":"bar"}]})).contains(">count<"));
}

#[test]
fn true_and_false_are_written_as_r_writes_them() {
    let t = Value::Table(Table::new(
        vec!["indel".into()],
        (0..5).map(|i| vec![Value::Bool(i % 2 == 0)]).collect(),
    ));
    let out = match call_plot_builtin(
        "layered_plot",
        vec![t, value(json!({"x":"indel","layers":[{"geom":"bar"}]}))],
    )
    .unwrap()
    {
        Value::Str(s) => s,
        _ => panic!("expected SVG"),
    };
    assert!(out.contains(">TRUE<") && out.contains(">FALSE<"));
}

#[test]
fn density_layers_estimate_with_a_gaussian_kernel() {
    let d = run(json!({"x":"dose","layers":[{"geom":"density","bandwidth":2}],"format":"data"}));
    let panel = &items(field(&d, "panels"))[0];
    let curves = items(field(&items(field(panel, "layers"))[0], "curves"));
    assert_eq!(curves.len(), 1);
    let Value::Table(t) = field(&curves[0], "data") else {
        panic!("expected a table")
    };
    // 512 points from the smallest dose to the largest.
    assert_eq!(t.rows.len(), 512);
    let at = |i: usize, j: usize| match &t.rows[i][j] {
        Value::Float(v) => *v,
        _ => panic!("expected a number"),
    };
    assert_eq!((at(0, 0), at(511, 0)), (1., 21.));
    let by_hand: f64 = (1..=21)
        .map(|v| (-0.5 * ((1. - v as f64) / 2.).powi(2)).exp())
        .sum::<f64>()
        / (21. * 2. * (2. * std::f64::consts::PI).sqrt());
    assert!((at(0, 1) - by_hand).abs() < 1e-12);
    // Each group gets its own curve, and a filled one its area.
    let out = svg(json!({"x":"dose","fill_by":"arm","layers":[{"geom":"density","alpha":0.5}]}));
    assert_eq!(out.matches("<polygon").count(), 3);
    assert!(out.contains(">density<"));
}

#[test]
fn density_and_bar_layers_compute_their_own_y() {
    for geom in ["density", "bar"] {
        let e = call_plot_builtin(
            "layered_plot",
            vec![
                table(),
                value(json!({"x":"arm","y":"dose","layers":[{"geom":geom}]})),
            ],
        );
        assert!(e.is_err(), "{geom} with a y column");
    }
}

#[test]
fn facet_layouts_set_panels_in_rows_or_columns() {
    let rows = svg(json!({"x":"dose","y":"response","facet_by":"arm","facet_layout":"rows"}));
    // Strips at the right, turned, and y labels on each of the three panels.
    assert_eq!(rows.matches("rotate(90)").count(), 3);
    let columns = svg(json!({"x":"dose","y":"response","facet_by":"arm","facet_layout":"columns"}));
    assert_eq!(columns.matches("rotate(90)").count(), 0);
    // facet_grid labels the y axis on the first column only.
    let wrap = svg(json!({"x":"dose","y":"response","facet_by":"arm","facet_columns":3}));
    assert!(columns.matches(">4<").count() < wrap.matches(">4<").count());
    assert!(call_plot_builtin(
        "layered_plot",
        vec![
            table(),
            value(json!({"x":"dose","y":"response","facet_by":"arm","facet_layout":"grid"}))
        ],
    )
    .is_err());
}

#[test]
fn the_base_theme_and_a_font_family() {
    let out = svg(json!({"x":"arm","theme":"base","layers":[{"geom":"bar"}]}));
    assert!(out.contains("#BEBEBE") && !out.contains("#EBEBEB"));
    let font = svg(json!({"x":"dose","y":"response","font_family":"Bookman"}));
    assert!(font.contains("font-family='Bookman, Arial, sans-serif'"));
}

#[test]
fn review_fixes_for_bar_density_and_base() {
    // A numeric colour makes no groups: one density curve, not one per value.
    let d =
        run(json!({"x":"dose","color_by":"dose","layers":[{"geom":"density"}],"format":"data"}));
    let panel = &items(field(&d, "panels"))[0];
    assert_eq!(
        items(field(&items(field(panel, "layers"))[0], "curves")).len(),
        1
    );
    // Fill and colour on different columns group together.
    let d = run(
        json!({"x":"arm","fill_by":"arm","color_by":"batch","layers":[{"geom":"bar"}],"format":"data"}),
    );
    let panel = &items(field(&d, "panels"))[0];
    assert_eq!(
        items(field(&items(field(panel, "layers"))[0], "bars")).len(),
        21
    );
    // The base theme keeps a subtitle.
    let out = svg(
        json!({"x":"arm","theme":"base","title":"T","subtitle":"Sub","layers":[{"geom":"bar"}]}),
    );
    assert!(out.contains(">Sub<"));
    // Levels of a Bool column may be written in lower case.
    let t = Value::Table(Table::new(
        vec!["indel".into()],
        (0..4).map(|i| vec![Value::Bool(i % 2 == 0)]).collect(),
    ));
    assert!(call_plot_builtin(
        "layered_plot",
        vec![
            t,
            value(json!({"x":"indel","x_levels":["false","true"],"layers":[{"geom":"bar"}]}))
        ],
    )
    .is_ok());
    // Base bars below zero end at zero.
    let neg = Value::Table(Table::new(
        vec!["k".into(), "v".into()],
        vec![
            vec![value(json!("a")), value(json!(-3))],
            vec![value(json!("b")), value(json!(-5))],
        ],
    ));
    let d = call_plot_builtin(
        "layered_plot",
        vec![
            neg,
            value(
                json!({"x":"k","y":"v","theme":"base","layers":[{"geom":"col"}],"format":"data"}),
            ),
        ],
    )
    .unwrap();
    let Value::List(yd) = field(&d, "y_domain") else {
        panic!("expected a list")
    };
    let top = match &yd[1] {
        Value::Float(v) => *v,
        _ => panic!("expected a number"),
    };
    assert!(top > 0. && top < 0.1, "{top}");
}

/// The panel's rectangle in theme_grey's panel grey: x, y, width, height.
fn panel(out: &str) -> (f64, f64, f64, f64) {
    let at = out.find("fill='#EBEBEB'").expect("a grey panel");
    let start = out[..at].rfind("<rect").unwrap();
    let get = |k: &str| -> f64 {
        let tag = &out[start..at];
        let from = tag.find(&format!(" {k}='")).unwrap() + k.len() + 3;
        tag[from..].split('\'').next().unwrap().parse().unwrap()
    };
    (get("x"), get("y"), get("width"), get("height"))
}

#[test]
fn minimal_theme_turned_ticks_fixed_ratio_and_named_colours() {
    // theme_minimal: no border, ticks or strip fill, unlike theme_bw.
    let bw = svg(json!({"x":"dose","y":"response","theme":"bw"}));
    let minimal = svg(json!({"x":"dose","y":"response","theme":"minimal"}));
    assert!(bw.contains("#333333") && !minimal.contains("#333333"));
    // Tick labels turned as element_text(angle = 45, hjust = 1).
    let turned = svg(json!({"x":"arm","y":"response","x_tick_angle":45,"x_tick_hjust":1}));
    assert!(turned.contains("rotate(-45)' text-anchor='end'"));
    // coord_fixed: a unit of y as long as a unit of x; y spans 6, x 20.
    let (_, _, w, h) = panel(&svg(json!({"x":"dose","y":"response","coord_fixed":true})));
    assert!((h / w - 6. / 20.).abs() < 1e-9, "{w} {h}");
    let (_, _, w, h) = panel(&svg(json!({"x":"dose","y":"response","coord_fixed":2})));
    assert!((h / w - 12. / 20.).abs() < 1e-9, "{w} {h}");
    // Colours named for levels; a level not named is grey50.
    let named =
        svg(json!({"x":"dose","y":"response","color_by":"arm","palette":{"arm-0":"#FF0000"}}));
    assert!(named.contains("#FF0000") && named.contains("#7F7F7F"));
    // A numeric colour runs through viridis when it is the palette.
    let viridis = svg(json!({"x":"dose","y":"response","color_by":"dose","palette":"viridis"}));
    assert!(viridis.contains("rgb(68,1,84)") && viridis.contains("rgb(253,231,37)"));
    // geom_point(size = 5): a radius of 7.9 pixels.
    let big = svg(json!({"x":"dose","y":"response","layers":[{"geom":"point","size":5}]}));
    assert!(big.contains("r='7.90"), "{}", &big[..200]);
    // Wide y labels push the panel right, as ggplot sizes the axis.
    let (left, _, _, _) = panel(&svg(json!({"x":"dose","y":"response"})));
    let (wide, _, _, _) = panel(&svg(
        json!({"x":"dose","y":"response","y_breaks":[2, 4, 100000]}),
    ));
    assert_eq!(left, 47.);
    assert!(wide > 60., "{wide}");
}

#[test]
fn hex_layers_and_layers_with_their_own_data() {
    // 21 points in hexagons a bins-th of the range wide: every row counted once.
    let d =
        run(json!({"x":"dose","y":"response","layers":[{"geom":"hex","bins":5}],"format":"data"}));
    let layer = &items(field(&items(field(&d, "panels"))[0], "layers"))[0];
    let hexes = match field(layer, "hexes") {
        Value::Table(t) => t.clone(),
        _ => panic!("expected a table of hexagons"),
    };
    let total: f64 = hexes
        .rows
        .iter()
        .map(|r| match &r[2] {
            Value::Float(v) => *v,
            _ => 0.,
        })
        .sum();
    assert_eq!(total, 21.);
    // The count on a log scale takes a colourbar titled count.
    let out = svg(
        json!({"x":"dose","y":"response","fill_scale":"log","layers":[{"geom":"hex","bins":5}]}),
    );
    assert!(out.contains("<polygon") && out.contains(">count<"));
    // A layer's own table: its rows are drawn by it alone.
    let own = Value::Table(Table::new(
        vec!["dose".into(), "response".into()],
        vec![
            vec![Value::Float(1.), Value::Float(100.)],
            vec![Value::Float(21.), Value::Float(100.)],
        ],
    ));
    let mut second = match value(json!({"geom":"point"})) {
        Value::Record(r) => r.as_ref().clone(),
        _ => unreachable!(),
    };
    second.insert("data".into(), own);
    let mut o = match value(json!({"x":"dose","y":"response","format":"data"})) {
        Value::Record(r) => r.as_ref().clone(),
        _ => unreachable!(),
    };
    o.insert(
        "layers".into(),
        Value::List(vec![value(json!({"geom":"point"})), Value::Record(second.into())].into()),
    );
    let d = call_plot_builtin("layered_plot", vec![table(), Value::Record(o.into())]).unwrap();
    let layers = items(field(&items(field(&d, "panels"))[0], "layers"));
    assert_eq!(items(field(&layers[0], "points")).len(), 21);
    assert_eq!(items(field(&layers[1], "points")).len(), 2);
}

/// A layer's data given as plain columns or as records, as the SDKs pass it,
/// draws the same as a Table.
#[test]
fn layer_data_as_columns_or_records() {
    let base = make_table(
        vec!["x", "y"],
        vec![
            vec![Value::Float(1.0), Value::Float(2.0)],
            vec![Value::Float(3.0), Value::Float(4.0)],
        ],
    );
    let svg = |data: Value| {
        let opts = make_opts(vec![
            ("format", Value::Str("svg".into())),
            ("x", Value::Str("x".into())),
            ("y", Value::Str("y".into())),
            (
                "layers",
                Value::List(
                    vec![
                        make_opts(vec![("geom", Value::Str("point".into()))]),
                        make_opts(vec![("geom", Value::Str("line".into())), ("data", data)]),
                    ]
                    .into(),
                ),
            ),
        ]);
        match call_plot_builtin("layered_plot", vec![base.clone(), opts]).unwrap() {
            Value::Str(s) => s,
            other => panic!("{other:?}"),
        }
    };
    let floats = |v: &[f64]| {
        Value::List(
            v.iter()
                .map(|x| Value::Float(*x))
                .collect::<Vec<_>>()
                .into(),
        )
    };
    let table = make_table(
        vec!["x", "y"],
        vec![
            vec![Value::Float(0.0), Value::Float(1.0)],
            vec![Value::Float(5.0), Value::Float(3.0)],
        ],
    );
    let columns = make_opts(vec![("x", floats(&[0.0, 5.0])), ("y", floats(&[1.0, 3.0]))]);
    let records = Value::List(
        vec![
            make_opts(vec![("x", Value::Float(0.0)), ("y", Value::Float(1.0))]),
            make_opts(vec![("x", Value::Float(5.0)), ("y", Value::Float(3.0))]),
        ]
        .into(),
    );
    let expected = svg(table);
    assert_eq!(svg(columns), expected);
    assert_eq!(svg(records), expected);
    let uneven = make_opts(vec![("x", floats(&[0.0, 5.0])), ("y", floats(&[1.0]))]);
    let opts = make_opts(vec![
        ("x", Value::Str("x".into())),
        ("y", Value::Str("y".into())),
        (
            "layers",
            Value::List(
                vec![make_opts(vec![
                    ("geom", Value::Str("line".into())),
                    ("data", uneven),
                ])]
                .into(),
            ),
        ),
    ]);
    assert!(call_plot_builtin("layered_plot", vec![base.clone(), opts]).is_err());
}

fn make_table(cols: Vec<&str>, rows: Vec<Vec<Value>>) -> Value {
    Value::Table(Table::new(cols.into_iter().map(String::from).collect(), rows).into())
}

fn make_opts(pairs: Vec<(&str, Value)>) -> Value {
    Value::Record(
        pairs
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect::<RecordMap>()
            .into(),
    )
}
