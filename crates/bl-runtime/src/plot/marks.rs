//! Names for the marks of a plot, shown when the pointer rests on one.
//!
//! A named mark carries a `<title>`, which every SVG viewer shows on hover,
//! and `data-label` and `data-value` for a page that wants to show its own.
//! Nothing that is drawn changes.

use super::*;
use bl_core::value::RecordMap;

/// The most marks named unless the `names` option says otherwise. Each adds
/// about 150 bytes, so this keeps the names of a plot under 200 KB.
const DEFAULT_NAMED: usize = 1_000;

/// What a mark stands for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MarkName {
    /// The gene, sample, cell or variant; empty when the data has no names.
    pub(crate) label: String,
    /// The values the mark was drawn from, for a reader.
    pub(crate) value: String,
}

/// The names of the marks that get one, by mark.
pub(crate) type MarkNames = Vec<Option<MarkName>>;

/// Columns that name a row, in the order they are looked for.
const NAME_COLUMNS: [&str; 3] = ["gene", "name", "id"];
/// Others that do when they hold text.
const TEXT_NAME_COLUMNS: [&str; 11] = [
    "symbol",
    "gene_name",
    "gene_id",
    "snp",
    "rsid",
    "variant",
    "sample",
    "sample_id",
    "cell",
    "cell_id",
    "barcode",
];

/// The names of the rows of `data`, a Table or a List of Records: the column
/// in the option `name_col`, or the first that looks like a name.
pub(crate) fn row_names(
    data: &Value,
    opts: &RecordMap,
    builtin: &str,
) -> Result<Option<Vec<String>>> {
    let text = |value: &Value| match value {
        Value::Nil => String::new(),
        Value::Str(text) => text.clone(),
        other => format!("{other}"),
    };
    let column = |name: &str| -> Option<Vec<Value>> {
        match data {
            Value::Table(table) => {
                let index = table.col_index(name)?;
                Some(table.rows.iter().map(|row| row[index].clone()).collect())
            }
            Value::List(items) => {
                let values: Vec<Value> = items
                    .iter()
                    .filter_map(|item| match item {
                        Value::Record(record) => {
                            Some(record.get(name).cloned().unwrap_or(Value::Nil))
                        }
                        _ => None,
                    })
                    .collect();
                values
                    .iter()
                    .any(|value| !matches!(value, Value::Nil))
                    .then_some(values)
            }
            _ => None,
        }
    };
    if let Some(wanted) = opts.get("name_col") {
        let wanted = wanted.as_str().ok_or_else(|| {
            BioLangError::type_error(
                format!("{builtin}() option 'name_col' must be the name of a column"),
                None,
            )
        })?;
        return match column(wanted) {
            Some(values) => Ok(Some(values.iter().map(text).collect())),
            None => Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("{builtin}(): column '{wanted}' not found"),
                None,
            )),
        };
    }
    let found = NAME_COLUMNS
        .iter()
        .find_map(|name| column(name))
        .or_else(|| {
            TEXT_NAME_COLUMNS.iter().find_map(|name| {
                column(name)
                    .filter(|values| values.iter().any(|value| matches!(value, Value::Str(_))))
            })
        });
    Ok(found.map(|values| values.iter().map(text).collect()))
}

/// How a figure is presented, whatever its data: options that any plot may
/// take and that a specification has to keep for when it is drawn.
const PRESENTATION: [&str; 14] = [
    "names",
    "theme",
    "palette",
    "title",
    "subtitle",
    "caption",
    "xlabel",
    "ylabel",
    "xlab",
    "ylab",
    "legend",
    "legend_title",
    "panel_border",
    "point_radius",
];

/// Keep the presentation options in a plot specification, for when it is
/// drawn. What the plot has put in its specification itself stays.
pub(crate) fn keep_options(spec: Value, opts: &RecordMap) -> Value {
    let Value::Record(map) = &spec else {
        return spec;
    };
    let given = PRESENTATION
        .iter()
        .filter_map(|key| Some((key.to_string(), opts.get(*key)?.clone())))
        .collect::<Vec<_>>();
    if given.is_empty() {
        return spec;
    }
    let mut record = map.as_ref().clone();
    if let Some(Value::Record(options)) = record.get("options") {
        let mut options = options.as_ref().clone();
        for (key, value) in given {
            if key == "names" || !options.contains_key(&key) {
                options.insert(key, value);
            }
        }
        record.insert("options".into(), Value::Record(options.into()));
    } else if let Some(names) = opts.get("names") {
        record.insert("names".into(), names.clone());
    }
    Value::Record(record.into())
}

/// The `names` option: how many marks may be named.
fn name_limit(opts: &RecordMap, builtin: &str) -> Result<usize> {
    match opts.get("names") {
        None | Some(Value::Nil) => Ok(DEFAULT_NAMED),
        Some(Value::Bool(true)) => Ok(usize::MAX),
        Some(Value::Bool(false)) => Ok(0),
        Some(Value::Int(count)) if *count >= 0 => Ok(*count as usize),
        Some(_) => Err(BioLangError::type_error(
            format!("{builtin}() option 'names' must be a whole number of marks to name, or Bool"),
            None,
        )),
    }
}

/// Choose the marks to name and make their names. Up to the limit all are
/// named; past it, those with the highest `rank`, and a mark whose rank is
/// not a number is passed over.
pub(crate) fn mark_names(
    opts: &RecordMap,
    builtin: &str,
    count: usize,
    rank: impl Fn(usize) -> f64,
    name: impl Fn(usize) -> MarkName,
) -> Result<MarkNames> {
    let limit = name_limit(opts, builtin)?;
    if count <= limit {
        return Ok((0..count).map(|mark| Some(name(mark))).collect());
    }
    let mut ranked: Vec<(f64, usize)> = (0..count)
        .map(|mark| (rank(mark), mark))
        .filter(|(rank, _)| !rank.is_nan())
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut names = vec![None; count];
    for (_, mark) in ranked.into_iter().take(limit) {
        names[mark] = Some(name(mark));
    }
    Ok(names)
}

/// A number for a name: four significant digits, without trailing noughts.
pub(crate) fn mark_number(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return format!("{value}");
    }
    let size = value.abs();
    if !(1e-3..1e6).contains(&size) {
        let text = format!("{value:.3e}");
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = if digits.contains('.') {
            digits.trim_end_matches('0').trim_end_matches('.')
        } else {
            digits
        };
        return format!("{digits}e{power}");
    }
    let decimals = (3 - size.log10().floor() as i32).max(0) as usize;
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

pub(crate) fn escape_mark(text: &str) -> String {
    text.chars()
        // Characters XML 1.0 has no way to write would make the file unreadable.
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&apos;".to_string(),
            // plot_grid() refuses a panel with something like ` onclick=`.
            '=' => "&#61;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// `element`, a self-closing SVG element, with a name.
pub(crate) fn named_element(element: &str, name: &MarkName) -> String {
    let Some(body) = element.trim_end().strip_suffix("/>") else {
        return element.to_string();
    };
    let tag: String = element
        .chars()
        .skip(1)
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    let (label, value) = (escape_mark(&name.label), escape_mark(&name.value));
    let mut out = body.trim_end().to_string();
    if !label.is_empty() {
        out.push_str(&format!(" data-label=\"{label}\""));
    }
    if !value.is_empty() {
        out.push_str(&format!(" data-value=\"{value}\""));
    }
    let separator = if label.is_empty() || value.is_empty() {
        ""
    } else {
        ": "
    };
    out.push_str(&format!(
        "><title>{label}{separator}{value}</title></{tag}>"
    ));
    out
}

impl SvgCanvas {
    /// Name the element drawn last.
    pub(crate) fn name_last(&mut self, name: &MarkName) {
        if let Some(element) = self.elements.last_mut() {
            *element = named_element(element, name);
        }
    }

    /// An unseen square that only answers the pointer, for a mark that is part
    /// of an image. Not a circle, so that circles are still the points drawn
    /// one by one.
    pub(crate) fn add_name_target(&mut self, x: f64, y: f64, radius: f64, name: &MarkName) {
        let (left, top, size) = (x - radius, y - radius, 2.0 * radius);
        self.elements.push(named_element(
            &format!(
                r#"<rect x="{left:.1}" y="{top:.1}" width="{size:.1}" height="{size:.1}" fill="none" pointer-events="all" />"#
            ),
            name,
        ));
    }

    /// `add_scatter` with names on some of the points.
    pub(crate) fn add_named_scatter<S: AsRef<str>>(
        &mut self,
        points: &[(f64, f64, S)],
        names: &MarkNames,
        radius: f64,
        area: (f64, f64, f64, f64),
        choice: RasterChoice,
    ) {
        let first = self.elements.len();
        self.add_scatter(points, radius, area, choice);
        for (index, name) in names.iter().enumerate() {
            let Some(name) = name else { continue };
            if choice.enabled {
                let (x, y, _) = &points[index];
                self.add_name_target(*x, *y, radius, name);
            } else {
                let element = &mut self.elements[first + index];
                *element = named_element(element, name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_four_digits() {
        for (value, text) in [
            (2.0, "2"),
            (2.13456, "2.135"),
            (-0.5, "-0.5"),
            (1234.56, "1235"),
            (0.00001234, "1.234e-5"),
            (1e-300, "1e-300"),
            (2.5e7, "2.5e7"),
            (0.0, "0"),
            (100.0, "100"),
        ] {
            assert_eq!(mark_number(value), text);
        }
    }

    #[test]
    fn past_the_limit_the_highest_ranked_are_named() {
        let opts = RecordMap::from([("names".to_string(), Value::Int(2))]);
        let rank = [1.0, f64::NAN, 5.0, 3.0];
        let names = mark_names(&opts, "volcano", 4, |i| rank[i], |_| MarkName::default()).unwrap();
        let named: Vec<bool> = names.iter().map(Option::is_some).collect();
        assert_eq!(named, [false, false, true, true]);
        let off = RecordMap::from([("names".to_string(), Value::Bool(false))]);
        let names = mark_names(&off, "volcano", 4, |i| rank[i], |_| MarkName::default()).unwrap();
        assert!(names.iter().all(Option::is_none));
    }

    #[test]
    fn a_name_cannot_break_out_of_its_element() {
        let name = MarkName {
            label: "a\"><script>x</script>\u{1}&".into(),
            value: "1 < 2".into(),
        };
        assert_eq!(
            named_element(r##"<circle r="1" fill="#333" />"##, &name),
            "<circle r=\"1\" fill=\"#333\" data-label=\"a&quot;&gt;&lt;script&gt;x&lt;/script&gt;&amp;\" data-value=\"1 &lt; 2\"><title>a&quot;&gt;&lt;script&gt;x&lt;/script&gt;&amp;: 1 &lt; 2</title></circle>"
        );
    }
}
