//! GraphPad Prism `.pzfx` files: the XML format Prism wrote up to version 9
//! and still reads. Tables come out the way R's pzfx package reads them:
//! the X column, row titles, then each Y column, one column per subcolumn
//! named by the table's format ("Dose", "Compound A_1", "IL-6_MEAN",
//! "IL-6_SD", "IL-6_N"). Cells Prism marks as excluded become nil, or keep
//! their value with {strike: "keep"}, or gain a "*" with {strike: "star"}.
//!
//! The parser takes a string, so it works the same in WASM; only reading
//! the file touches the filesystem.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Table, Value};

fn invalid(message: impl Into<String>) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message.into(), None)
}

/// Text of a file, decoding UTF-16 when it starts with a byte-order mark.
pub fn decode_text(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(
            &rest
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
        ),
        [0xFE, 0xFF, rest @ ..] => String::from_utf16_lossy(
            &rest
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
        ),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn parse(xml: &str) -> Result<roxmltree::Document<'_>> {
    let doc = roxmltree::Document::parse(xml)
        .map_err(|e| invalid(format!("not a readable Prism .pzfx file: {e}")))?;
    let root = doc.root_element().tag_name().name().to_string();
    if root != "GraphPadPrismFile" {
        return Err(invalid(format!(
            "not a Prism .pzfx file: the document is <{root}>, not <GraphPadPrismFile>. \
             (Prism 10's .prism files are a different format; save as .pzfx from Prism.)"
        )));
    }
    Ok(doc)
}

fn tables<'a, 'input>(doc: &'a roxmltree::Document<'input>) -> Vec<roxmltree::Node<'a, 'input>> {
    doc.descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "Table" | "HugeTable"))
        .collect()
}

fn child<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    tag: &str,
) -> Option<roxmltree::Node<'a, 'input>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
}

fn text_of(node: roxmltree::Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect::<String>()
}

fn title(node: roxmltree::Node<'_, '_>) -> Option<String> {
    child(node, "Title").map(|t| text_of(t).trim().to_string())
}

/// The titles of a file's tables, in order.
pub fn pzfx_table_titles(xml: &str) -> Result<Vec<String>> {
    let doc = parse(xml)?;
    Ok(tables(&doc)
        .into_iter()
        .map(|t| title(t).unwrap_or_default())
        .collect())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Strike {
    Exclude,
    Keep,
    Star,
}

pub enum Which {
    Index(usize),
    Title(String),
}

/// One subcolumn's cells: text, or None for an empty or excluded cell.
fn subcolumn_cells(sub: roxmltree::Node<'_, '_>, strike: Strike) -> Vec<Option<String>> {
    sub.children()
        .filter(|n| n.is_element() && n.tag_name().name() == "d")
        .map(|d| {
            let text = text_of(d).trim().to_string();
            let value = (!text.is_empty()).then_some(text);
            if d.attribute("Excluded") == Some("1") {
                match strike {
                    Strike::Exclude => None,
                    Strike::Keep => value,
                    Strike::Star => value.map(|v| format!("{v}*")),
                }
            } else {
                value
            }
        })
        .collect()
}

/// Numbers when every filled cell reads as one (a decimal comma counts, as
/// Prism writes it in some locales); otherwise the text. Starred cells
/// always stay text.
fn typed(cells: Vec<Option<String>>, strike: Strike) -> Vec<Value> {
    if strike != Strike::Star {
        let parsed: Vec<Option<f64>> = cells
            .iter()
            .map(|c| {
                c.as_ref()
                    .and_then(|t| t.replace(',', ".").parse::<f64>().ok())
            })
            .collect();
        if cells
            .iter()
            .zip(&parsed)
            .all(|(c, p)| c.is_some() == p.is_some())
        {
            return parsed
                .into_iter()
                .map(|p| p.map(Value::Float).unwrap_or(Value::Nil))
                .collect();
        }
    }
    cells
        .into_iter()
        .map(|c| c.map(Value::Str).unwrap_or(Value::Nil))
        .collect()
}

fn suffixes(format: &str, count: usize) -> Vec<String> {
    let fixed: &[&str] = match format {
        "error" => &["_X", "_ERROR"],
        "SDN" => &["_MEAN", "_SD", "_N"],
        "SEN" => &["_MEAN", "_SEM", "_N"],
        "CVN" => &["_MEAN", "_CV", "_N"],
        "SD" => &["_MEAN", "_SD"],
        "SE" => &["_MEAN", "_SE"],
        "CV" => &["_MEAN", "_CV"],
        "low-high" => &["_MEAN", "_PLUSERROR", "_MINUSERROR"],
        "upper-lower-limits" => &["_MEAN", "_UPPERLIMIT", "_LOWERLIMIT"],
        _ => &[],
    };
    if fixed.len() == count {
        fixed.iter().map(|s| s.to_string()).collect()
    } else {
        // Replicates, and any layout the format does not describe.
        (1..=count).map(|i| format!("_{i}")).collect()
    }
}

/// A column element as named columns of values.
fn read_column(
    node: roxmltree::Node<'_, '_>,
    default_name: &str,
    format: &str,
    strike: Strike,
) -> Vec<(String, Vec<Value>)> {
    let name = title(node).unwrap_or_else(|| default_name.to_string());
    let subs: Vec<Vec<Value>> = node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "Subcolumn")
        .map(|sub| typed(subcolumn_cells(sub, strike), strike))
        .collect();
    if subs.len() == 1 {
        return vec![(name, subs.into_iter().next().unwrap())];
    }
    let names = suffixes(format, subs.len());
    names
        .into_iter()
        .zip(subs)
        .map(|(suffix, values)| (format!("{name}{suffix}"), values))
        .collect()
}

/// One table of a .pzfx document as a BioLang table.
pub fn parse_pzfx(xml: &str, which: &Which, strike: Strike) -> Result<Table> {
    let doc = parse(xml)?;
    let all = tables(&doc);
    let titles: Vec<String> = all.iter().map(|t| title(*t).unwrap_or_default()).collect();
    let index = match which {
        Which::Index(i) => {
            if *i == 0 || *i > all.len() {
                return Err(invalid(format!(
                    "read_pzfx(): table {i} is out of range; the file has {} ({})",
                    all.len(),
                    titles.join(", ")
                )));
            }
            i - 1
        }
        Which::Title(name) => titles.iter().position(|t| t == name).ok_or_else(|| {
            invalid(format!(
                "read_pzfx(): no table titled '{name}'; the file has: {}",
                titles.join(", ")
            ))
        })?,
    };
    let table = all[index];
    let x_format = table.attribute("XFormat").unwrap_or("");
    let y_format = table.attribute("YFormat").unwrap_or("");
    let has_advanced = child(table, "XAdvancedColumn").is_some();

    let mut columns: Vec<(String, Vec<Value>)> = Vec::new();
    for node in table.children().filter(|n| n.is_element()) {
        let read = match node.tag_name().name() {
            // Dates: Prism keeps the typed text in XAdvancedColumn and day
            // numbers in XColumn. The text is what the user entered.
            "XColumn" if x_format == "date" && has_advanced => continue,
            "XColumn" => read_column(node, "X", x_format, strike),
            "XAdvancedColumn" if x_format == "date" => read_column(node, "X", "", strike),
            "RowTitlesColumn" => read_column(node, "ROWTITLE", "", strike),
            "YColumn" => read_column(node, "Y", y_format, strike),
            _ => continue,
        };
        let is_y = node.tag_name().name() == "YColumn";
        for (name, values) in read {
            if is_y || !values.is_empty() {
                columns.push((name, values));
            }
        }
    }
    // An empty <Title/> would leave a column with no name.
    for (name, _) in columns.iter_mut() {
        if name.is_empty() {
            *name = "Y".into();
        }
    }
    let rows = columns.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
    let names: Vec<String> = columns.iter().map(|(n, _)| n.clone()).collect();
    let data: Vec<Vec<Value>> = (0..rows)
        .map(|r| {
            columns
                .iter()
                .map(|(_, v)| v.get(r).cloned().unwrap_or(Value::Nil))
                .collect()
        })
        .collect();
    Ok(Table::new(names, data))
}
