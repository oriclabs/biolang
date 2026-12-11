//! Reading GenBank and EMBL records, one at a time.

use super::{
    parse_location, CommentBlock, Feature, Flavor, ParseError, QualifierValues, Record, Reference,
};

type Parsed<T> = Result<T, ParseError>;

fn bad<T>(line: usize, message: impl Into<String>) -> Parsed<T> {
    Err(ParseError {
        line,
        message: message.into(),
    })
}

/// The indent a feature's location and qualifiers have is 21 and a feature
/// key's is 5. Anything from here on is read as the former, as files from
/// other programs are often a column or two out.
const QUALIFIER_INDENT: usize = 15;

/// A header keyword with its lines and the sub-keywords under it.
struct Block {
    key: String,
    line: usize,
    lines: Vec<String>,
    children: Vec<Block>,
}

impl Block {
    fn joined(&self) -> String {
        join_words(&self.lines)
    }
}

fn join_words(lines: &[String]) -> String {
    lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Reads records one at a time from the lines of a file, so that a file
/// larger than memory can be gone through. GenBank and EMBL records are told
/// apart by their first line.
pub struct Reader<I> {
    lines: I,
    line_no: usize,
    pushed: Option<String>,
    found: usize,
    finished: bool,
    /// What is worth telling the reader about but is not an error.
    pub warnings: Vec<String>,
}

impl<I: Iterator<Item = std::io::Result<String>>> Iterator for Reader<I> {
    type Item = Parsed<Record>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let result = self.next_record();
        if !matches!(result, Ok(Some(_))) {
            self.finished = true;
        }
        result.transpose()
    }
}

impl<I: Iterator<Item = std::io::Result<String>>> Reader<I> {
    pub fn new(lines: I) -> Self {
        Reader {
            lines,
            line_no: 0,
            pushed: None,
            found: 0,
            finished: false,
            warnings: Vec::new(),
        }
    }

    /// The next line without its line ending or trailing spaces.
    fn line(&mut self) -> Parsed<Option<String>> {
        if let Some(line) = self.pushed.take() {
            self.line_no += 1;
            return Ok(Some(line));
        }
        match self.lines.next() {
            None => Ok(None),
            Some(Ok(line)) => {
                self.line_no += 1;
                Ok(Some(line.trim_end().to_string()))
            }
            Some(Err(error)) => bad(self.line_no + 1, error.to_string()),
        }
    }

    fn push_back(&mut self, line: String) {
        self.line_no -= 1;
        self.pushed = Some(line);
    }

    fn next_record(&mut self) -> Parsed<Option<Record>> {
        // NCBI's release files open with a title page, so text before the
        // first record is passed over, unless it turns out to be all there is.
        let mut first_text: Option<(usize, String)> = None;
        loop {
            let Some(line) = self.line()? else {
                return match first_text {
                    Some((at, text)) => bad(
                        at,
                        format!(
                            "this is not a GenBank or EMBL file: no line starts with LOCUS or ID \
                             (found '{}')",
                            shorten(&text)
                        ),
                    ),
                    None => Ok(None),
                };
            };
            let line = line.trim_start_matches('\u{feff}').to_string();
            let mut record = if starts_with_word(&line, "LOCUS") {
                self.genbank_record(&line)?
            } else if line.starts_with("ID  ") {
                self.embl_record(&line)?
            } else if line.is_empty() || line == "//" {
                continue;
            } else if self.found > 0 {
                return bad(
                    self.line_no,
                    format!("expected another record, found '{}'", shorten(&line)),
                );
            } else {
                first_text.get_or_insert((self.line_no, line));
                continue;
            };
            self.found += 1;
            self.finish(&mut record)?;
            return Ok(Some(record));
        }
    }

    /// Checks made once the whole record is read.
    fn finish(&mut self, record: &mut Record) -> Parsed<()> {
        if record.accessions.is_empty() && record.name.is_empty() {
            return bad(
                record.line,
                "the record has neither a name nor an accession",
            );
        }
        let found = record.sequence.as_ref().map(|s| s.len() as i64);
        match (record.length, found) {
            (Some(expected), Some(found)) if expected != found => self.warnings.push(format!(
                "{} says it has {expected} {} but its sequence has {found}",
                record.id(),
                if record.protein { "residues" } else { "bases" },
            )),
            (None, _) => record.length = found,
            _ => {}
        }
        Ok(())
    }

    /// The end of the input inside a record: fine when the sequence is all
    /// there and only the closing `//` is missing, otherwise a cut-off file.
    fn ended_early(&mut self, record: &Record) -> Parsed<()> {
        let found = record.sequence.as_ref().map(|s| s.len() as i64);
        if found.is_some() && found == record.length {
            self.warnings
                .push(format!("{} has no // line at its end", record.id()));
            return Ok(());
        }
        bad(
            self.line_no,
            format!(
                "the file ends inside the record {}, before its // line",
                record.id()
            ),
        )
    }

    // ── GenBank ──────────────────────────────────────────────────────

    fn genbank_record(&mut self, locus: &str) -> Parsed<Record> {
        let mut record = Record::new(Flavor::GenBank);
        record.line = self.line_no;
        parse_locus(&locus["LOCUS".len()..], self.line_no, &mut record)?;
        let mut blocks: Vec<Block> = Vec::new();
        loop {
            let Some(line) = self.line()? else {
                apply_genbank_header(&blocks, &mut record)?;
                self.ended_early(&record)?;
                return Ok(record);
            };
            let at = self.line_no;
            if line == "//" {
                apply_genbank_header(&blocks, &mut record)?;
                return Ok(record);
            }
            if line.is_empty() {
                if let Some(last) = blocks.last_mut() {
                    last.lines.push(String::new());
                }
                continue;
            }
            if starts_with_word(&line, "FEATURES") {
                self.features(Flavor::GenBank, &mut record)?;
                continue;
            }
            if starts_with_word(&line, "ORIGIN") {
                apply_genbank_header(&blocks, &mut record)?;
                return self.sequence_lines(record);
            }
            if starts_with_word(&line, "LOCUS") {
                return bad(
                    at,
                    format!("a new record starts before the // line of {}", record.name),
                );
            }
            let indent = indent_of(&line);
            let text = &line[indent..];
            let word = text.split(' ').next().unwrap_or("");
            let keyword = word.len() > 1
                && word
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
            let block = |key: &str, rest: &str| Block {
                key: key.to_string(),
                line: at,
                lines: vec![rest.trim_start().to_string()],
                children: Vec::new(),
            };
            match blocks.last_mut() {
                _ if indent == 0 && keyword => blocks.push(block(word, &text[word.len()..])),
                Some(last) if (1..5).contains(&indent) && keyword => {
                    last.children.push(block(word, &text[word.len()..]));
                }
                Some(last) if indent > 0 => {
                    // Keep the layout of a comment's lines.
                    let rest = line[indent.min(12)..].to_string();
                    match last.children.last_mut() {
                        Some(child) => child.lines.push(rest),
                        None => last.lines.push(rest),
                    }
                }
                _ => {
                    return bad(
                        at,
                        format!("expected a header keyword, found '{}'", shorten(&line)),
                    )
                }
            }
        }
    }

    /// The numbered lines of sequence after `ORIGIN` or `SQ`, up to `//`.
    fn sequence_lines(&mut self, mut record: Record) -> Parsed<Record> {
        let expected = record.length.and_then(|n| usize::try_from(n).ok());
        let mut sequence = String::with_capacity(expected.unwrap_or(0).min(1 << 28));
        loop {
            let Some(line) = self.line()? else {
                record.sequence = (!sequence.is_empty()).then_some(sequence);
                self.ended_early(&record)?;
                return Ok(record);
            };
            if line == "//" {
                record.sequence =
                    (!sequence.is_empty() || record.length == Some(0)).then_some(sequence);
                return Ok(record);
            }
            if starts_with_word(&line, "LOCUS") || line.starts_with("ID  ") {
                return bad(
                    self.line_no,
                    format!("a new record starts before the // line of {}", record.id()),
                );
            }
            // A count of bases stands before the line (GenBank) or after it
            // (EMBL); a number elsewhere belongs to neither.
            let words: Vec<&str> = line.split_whitespace().collect();
            for (i, word) in words.iter().enumerate() {
                let outer = i == 0 || i + 1 == words.len();
                if outer && word.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                let wrong = word
                    .chars()
                    .find(|c| !c.is_ascii_alphabetic() && !matches!(c, '*' | '-'));
                if let Some(wrong) = wrong {
                    return bad(
                        self.line_no,
                        format!(
                            "'{wrong}' in the sequence of {}: '{}'",
                            record.id(),
                            shorten(&line)
                        ),
                    );
                }
                sequence.extend(word.chars().map(|c| c.to_ascii_uppercase()));
            }
        }
    }

    // ── The feature table ────────────────────────────────────────────

    /// Read features until a line that is not indented (GenBank) or does not
    /// start with FT (EMBL), which is put back.
    fn features(&mut self, flavor: Flavor, record: &mut Record) -> Parsed<()> {
        while let Some(line) = self.feature_line(flavor)? {
            let at = self.line_no;
            let text = line.trim_start();
            if indent_of(&line) >= QUALIFIER_INDENT || text.starts_with('/') {
                return bad(at, format!("expected a feature, found '{}'", shorten(text)));
            }
            let (kind, first) = text.split_once(' ').unwrap_or((text, ""));
            let mut location = first.trim().to_string();
            // The location may go on over further lines.
            while let Some(line) = self.feature_line(flavor)? {
                let text = line.trim_start();
                if text.starts_with('/') || indent_of(&line) < QUALIFIER_INDENT {
                    self.give_back(flavor, line);
                    break;
                }
                location.push_str(text);
            }
            location.retain(|c| !c.is_whitespace());
            let parsed = parse_location(&location, record.length, record.circular())
                .or_else(|reason| bad(at, format!("{kind}: {reason}")))?;
            let qualifiers = self.qualifiers(flavor, kind)?;
            record.features.push(Feature {
                kind: kind.to_string(),
                location_text: location,
                location: parsed,
                qualifiers,
            });
        }
        Ok(())
    }

    /// The next line of the feature table laid out as GenBank has it, or
    /// `None` at the end of the table.
    fn feature_line(&mut self, flavor: Flavor) -> Parsed<Option<String>> {
        while let Some(line) = self.line()? {
            return Ok(Some(match flavor {
                Flavor::GenBank if line.is_empty() => continue,
                Flavor::GenBank if line.starts_with(' ') => line,
                Flavor::Embl if line == "FT" || line.is_empty() => continue,
                Flavor::Embl if line.starts_with("FT ") => format!("  {}", &line[2..]),
                _ => {
                    self.push_back(line);
                    return Ok(None);
                }
            }));
        }
        Ok(None)
    }

    /// Put back a line [`feature_line`](Self::feature_line) returned.
    fn give_back(&mut self, flavor: Flavor, line: String) {
        self.push_back(match flavor {
            Flavor::GenBank => line,
            Flavor::Embl => format!("FT{}", &line[2..]),
        });
    }

    fn qualifiers(&mut self, flavor: Flavor, kind: &str) -> Parsed<Vec<(String, QualifierValues)>> {
        let mut qualifiers: Vec<(String, QualifierValues)> = Vec::new();
        while let Some(line) = self.feature_line(flavor)? {
            let at = self.line_no;
            let text = line.trim_start().to_string();
            let Some(qualifier) = text.strip_prefix('/') else {
                if indent_of(&line) < QUALIFIER_INDENT {
                    self.give_back(flavor, line);
                    break;
                }
                return bad(
                    at,
                    format!(
                        "expected a /qualifier of {kind}, found '{}'",
                        shorten(&text)
                    ),
                );
            };
            let (name, value) = match qualifier.split_once('=') {
                None => (qualifier.trim(), None),
                Some((name, value)) => (name.trim(), Some(value.trim_start())),
            };
            if name.is_empty() || name.contains(|c: char| c.is_whitespace() || c == '"') {
                return bad(at, format!("'{}' is not a qualifier", shorten(&text)));
            }
            let value = match value {
                None => None,
                Some(value) => Some(match value.strip_prefix('"') {
                    Some(open) => self.quoted(flavor, name, open, at)?,
                    None => self.unquoted(flavor, value)?,
                }),
            };
            match qualifiers.iter_mut().find(|(key, _)| key == name) {
                Some((_, values)) => values.push(value),
                None => qualifiers.push((name.to_string(), vec![value])),
            }
        }
        Ok(qualifiers)
    }

    /// A value in double quotes, which may run over many lines. A quote
    /// inside it is written twice.
    fn quoted(&mut self, flavor: Flavor, name: &str, open: &str, at: usize) -> Parsed<String> {
        let mut lines = vec![open.to_string()];
        while !closes_quote(lines.last().map_or("", String::as_str)) {
            match self.feature_line(flavor)? {
                Some(line) if indent_of(&line) >= QUALIFIER_INDENT => {
                    lines.push(line.trim_start().to_string());
                }
                _ => return bad(at, format!("the quote /{name}=\" opens is never closed")),
            }
        }
        // A protein is wrapped anywhere; other text was broken at a space.
        let protein = name == "translation";
        let mut text = lines.join(if protein { "" } else { " " });
        text.pop();
        if protein {
            text.retain(|c| !c.is_whitespace());
        }
        Ok(text.replace("\"\"", "\""))
    }

    /// A value without quotes goes on while its brackets are open.
    fn unquoted(&mut self, flavor: Flavor, first: &str) -> Parsed<String> {
        let mut value = first.to_string();
        while value.matches('(').count() > value.matches(')').count() {
            let Some(line) = self.feature_line(flavor)? else {
                break;
            };
            if line.trim_start().starts_with('/') || indent_of(&line) < QUALIFIER_INDENT {
                self.give_back(flavor, line);
                break;
            }
            value.push(' ');
            value.push_str(line.trim_start());
        }
        Ok(value)
    }

    // ── EMBL ─────────────────────────────────────────────────────────

    fn embl_record(&mut self, id: &str) -> Parsed<Record> {
        let mut record = Record::new(Flavor::Embl);
        record.line = self.line_no;
        parse_embl_id(&id[2..], self.line_no, &mut record)?;
        // Line code, data and line number, in file order.
        let mut header: Vec<(String, String, usize)> = Vec::new();
        loop {
            let Some(line) = self.line()? else {
                apply_embl_header(&header, &mut record)?;
                self.ended_early(&record)?;
                return Ok(record);
            };
            let at = self.line_no;
            if line == "//" {
                apply_embl_header(&header, &mut record)?;
                return Ok(record);
            }
            if line.is_empty() {
                continue;
            }
            let (code, rest) = line.split_once(' ').unwrap_or((&line, ""));
            if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
                return bad(
                    at,
                    format!(
                        "expected a two-letter line code, found '{}'",
                        shorten(&line)
                    ),
                );
            }
            match code {
                "XX" | "FH" => {}
                "ID" => {
                    return bad(
                        at,
                        format!("a new record starts before the // line of {}", record.name),
                    )
                }
                "FT" => {
                    self.push_back(line);
                    self.features(Flavor::Embl, &mut record)?;
                }
                "SQ" => {
                    apply_embl_header(&header, &mut record)?;
                    return self.sequence_lines(record);
                }
                _ => {
                    // Three spaces stand between the code and its data.
                    let data = rest[indent_of(rest).min(2)..].to_string();
                    header.push((code.to_string(), data, at));
                }
            }
        }
    }
}

/// Whether the end of `text`, which follows an opening quote, is the closing
/// one. A quote within the value is doubled, so an odd run of them closes it.
fn closes_quote(text: &str) -> bool {
    text.bytes().rev().take_while(|b| *b == b'"').count() % 2 == 1
}

fn starts_with_word(line: &str, word: &str) -> bool {
    line.strip_prefix(word)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn shorten(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= 40 {
        return text.to_string();
    }
    let head: String = text.chars().take(37).collect();
    format!("{head}...")
}

// ── Header lines ─────────────────────────────────────────────────────

fn is_date(word: &str) -> bool {
    let b = word.as_bytes();
    b.len() == 11
        && b[2] == b'-'
        && b[6] == b'-'
        && b[..2].iter().all(u8::is_ascii_digit)
        && b[3..6].iter().all(u8::is_ascii_alphabetic)
        && b[7..].iter().all(u8::is_ascii_digit)
}

/// `name  length bp  molecule  topology  division  date`. Read by words, not
/// columns: long names have pushed the columns along since 2005, and cloning
/// programs never kept to them.
fn parse_locus(text: &str, at: usize, record: &mut Record) -> Parsed<()> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let is_number = |w: &str| w.bytes().all(|b| b.is_ascii_digit());
    let unit = (1..words.len())
        .find(|&i| matches!(words[i], "bp" | "aa" | "rc" | "BP" | "AA") && is_number(words[i - 1]));
    let Some(unit) = unit else {
        // `LOCUS  name` alone, as some programs write it.
        if let [name] = words.as_slice() {
            record.name = name.to_string();
            return Ok(());
        }
        return bad(
            at,
            "the LOCUS line has no length: expected a name, a number and bp or aa",
        );
    };
    if unit < 2 {
        return bad(at, "the LOCUS line has no name before the length");
    }
    record.name = words[..unit - 1].join(" ");
    let Ok(length) = words[unit - 1].parse::<i64>() else {
        return bad(at, format!("the length {} is too large", words[unit - 1]));
    };
    record.length = Some(length);
    record.protein = words[unit].eq_ignore_ascii_case("aa");
    let mut rest: Vec<&str> = words[unit + 1..].to_vec();
    if rest.last().is_some_and(|w| is_date(w)) {
        record.date = rest.pop().unwrap_or("").to_string();
    }
    let is_division = |w: &&str| {
        w.len() == 3 && w.bytes().all(|b| b.is_ascii_uppercase()) && !matches!(*w, "DNA" | "RNA")
    };
    if rest.last().is_some_and(is_division) {
        record.division = rest.pop().unwrap_or("").to_string();
    }
    let topology = |w: &&str| matches!(w.to_ascii_lowercase().as_str(), "linear" | "circular");
    if let Some(i) = rest.iter().position(topology) {
        record.topology = rest.remove(i).to_ascii_lowercase();
    }
    record.molecule_type = rest.join(" ");
    if record.protein && record.molecule_type.is_empty() {
        record.molecule_type = "protein".to_string();
    }
    Ok(())
}

/// A lone full stop stands for "nothing here".
fn not_dot(text: String) -> String {
    if text == "." {
        String::new()
    } else {
        text
    }
}

fn split_list(text: &str) -> Vec<String> {
    text.trim()
        .trim_end_matches('.')
        .split(';')
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .collect()
}

/// `ACC.2` as the accession and its version.
fn split_version(id: &str) -> (&str, Option<i64>) {
    match id.rsplit_once('.') {
        Some((accession, version)) if !accession.is_empty() => match version.parse() {
            Ok(n) => (accession, Some(n)),
            Err(_) => (id, None),
        },
        _ => (id, None),
    }
}

/// The stretches in `1 to 40; 60 to 90` (GenBank) or `1-40, 60-90` (EMBL).
fn reference_ranges(text: &str) -> Vec<(i64, i64)> {
    let mut numbers = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<i64>().ok());
    let mut ranges = Vec::new();
    while let (Some(a), Some(b)) = (numbers.next(), numbers.next()) {
        ranges.push((a, b));
    }
    ranges
}

/// Take the `##Name-START## ... ##Name-END##` blocks out of a comment.
fn take_structured(lines: &[String]) -> (String, Vec<CommentBlock>) {
    let mut plain: Vec<&str> = Vec::new();
    let mut blocks: Vec<CommentBlock> = Vec::new();
    let mut open: Option<CommentBlock> = None;
    for line in lines {
        let text = line.trim();
        if let Some((_, entries)) = open.as_mut() {
            if text.starts_with("##") && text.ends_with("-END##") {
                blocks.extend(open.take());
            } else if let Some((key, value)) = text.split_once("::") {
                entries.push((key.trim().to_string(), value.trim().to_string()));
            } else if let (Some((_, value)), false) = (entries.last_mut(), text.is_empty()) {
                value.push(' ');
                value.push_str(text);
            }
            continue;
        }
        match text
            .strip_prefix("##")
            .and_then(|t| t.strip_suffix("-START##"))
        {
            Some(name) => open = Some((name.to_string(), Vec::new())),
            None => plain.push(line.trim_end()),
        }
    }
    blocks.extend(open);
    let text = plain.join("\n");
    (text.trim_matches('\n').to_string(), blocks)
}

fn apply_genbank_header(blocks: &[Block], record: &mut Record) -> Parsed<()> {
    let mut comment: Vec<String> = Vec::new();
    for block in blocks {
        let text = block.joined();
        match block.key.as_str() {
            "DEFINITION" => {
                record.description = text.strip_suffix('.').unwrap_or(&text).to_string();
            }
            "ACCESSION" => {
                let mut words = text.split([' ', ';', ',']).filter(|w| !w.is_empty());
                for word in words.by_ref() {
                    if word == "REGION:" {
                        break;
                    }
                    record.accessions.push(word.to_string());
                }
                let region: String = words.collect();
                if !region.is_empty() {
                    record.other.push(("region".into(), region));
                }
            }
            "VERSION" => {
                let mut words = text.split_whitespace();
                if let Some(id) = words.next() {
                    let (accession, version) = split_version(id);
                    record.version = version;
                    if record.accessions.is_empty() {
                        record.accessions.push(accession.to_string());
                    }
                }
                if let Some(gi) = words.find_map(|w| w.strip_prefix("GI:")) {
                    record.other.push(("gi".into(), gi.to_string()));
                }
            }
            "DBLINK" | "PROJECT" => {
                let mut database = String::new();
                for line in &block.lines {
                    let mut line = line.trim();
                    if let Some((name, rest)) = line.split_once(':') {
                        // Before 2009: `PROJECT     GenomeProject:57779`.
                        database = match name.trim() {
                            "GenomeProject" => "Project".to_string(),
                            name => name.to_string(),
                        };
                        line = rest;
                    }
                    for value in line.split(',').map(str::trim).filter(|v| !v.is_empty()) {
                        record.dbxrefs.push(format!("{database}:{value}"));
                    }
                }
            }
            "KEYWORDS" => record.keywords = split_list(&text),
            "SOURCE" => {
                record.source = not_dot(text);
                if let Some(organism) = block.children.iter().find(|c| c.key == "ORGANISM") {
                    // The name may wrap; the lineage starts at the first line
                    // that has a semicolon or ends in a full stop.
                    let lines: Vec<&str> = organism
                        .lines
                        .iter()
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                        .collect();
                    let name_lines = lines
                        .iter()
                        .skip(1)
                        .position(|l| l.contains(';') || l.ends_with('.'))
                        .map_or(lines.len(), |i| i + 1);
                    record.organism = not_dot(lines[..name_lines].join(" "));
                    record.taxonomy = split_list(&lines[name_lines..].join(" "));
                }
            }
            "REFERENCE" => {
                let (number, rest) = text.split_once(' ').unwrap_or((&text, ""));
                let mut reference = Reference {
                    number: number.parse().ok(),
                    ranges: reference_ranges(rest),
                    ..Reference::default()
                };
                for child in &block.children {
                    let field = match child.key.as_str() {
                        "AUTHORS" => &mut reference.authors,
                        "CONSRTM" => &mut reference.consortium,
                        "TITLE" => &mut reference.title,
                        "JOURNAL" => &mut reference.journal,
                        "MEDLINE" => &mut reference.medline,
                        "PUBMED" => &mut reference.pubmed,
                        "REMARK" => &mut reference.remark,
                        other => {
                            return bad(child.line, format!("{other} is not part of a REFERENCE"))
                        }
                    };
                    *field = child.joined();
                }
                record.references.push(reference);
            }
            "COMMENT" => comment.extend(block.lines.iter().cloned()),
            "CONTIG" => record.contig = text.split_whitespace().collect(),
            // Counts of each base, dropped from the format in 2003; they say
            // nothing the sequence does not.
            "BASE" => {}
            key => {
                let mut lines = block.lines.clone();
                for child in &block.children {
                    lines.push(format!("{} {}", child.key, child.joined()));
                }
                let text: Vec<&str> = lines
                    .iter()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty())
                    .collect();
                push_line(
                    &mut record.other,
                    &key.to_ascii_lowercase(),
                    &text.join("\n"),
                );
            }
        }
    }
    (record.comment, record.structured_comment) = take_structured(&comment);
    Ok(())
}

/// `X56734; SV 1; linear; mRNA; STD; PLN; 1859 BP.`, or the layout used
/// before June 2006: `AF031001  standard; circular genomic DNA; PLN; 1859 BP.`
fn parse_embl_id(text: &str, at: usize, record: &mut Record) -> Parsed<()> {
    let body = text.trim().trim_end_matches('.');
    let fields: Vec<&str> = body.split(';').map(str::trim).collect();
    let size = fields.last().copied().unwrap_or("");
    let length = size
        .strip_suffix("BP")
        .or_else(|| size.strip_suffix("AA"))
        .map(str::trim)
        .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse::<i64>().ok());
    let Some(length) = length else {
        return bad(
            at,
            "the ID line does not end in a length such as '1859 BP.', so this is not an EMBL \
             record",
        );
    };
    record.length = Some(length);
    record.protein = size.ends_with("AA");
    match fields.as_slice() {
        [accession, version, topology, molecule, _class, division, _size]
            if !accession.is_empty() =>
        {
            record.name = accession.to_string();
            record.version = version
                .strip_prefix("SV")
                .and_then(|v| v.trim().parse().ok());
            record.topology = topology.to_ascii_lowercase();
            record.molecule_type = molecule.to_string();
            record.division = division.to_string();
            record.accessions.push(accession.to_string());
        }
        [name_and_class, molecule, division, _size] if !name_and_class.is_empty() => {
            record.name = name_and_class
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            record.division = division.to_string();
            record.molecule_type = molecule.to_string();
            record.topology = "linear".into();
            if let Some(rest) = molecule.strip_prefix("circular ") {
                record.topology = "circular".into();
                record.molecule_type = rest.trim().to_string();
            }
        }
        _ => {
            return bad(
                at,
                format!(
                    "the ID line has {} fields; an EMBL record has 7 ('X56734; SV 1; linear; \
                     mRNA; STD; PLN; 1859 BP.') or, before 2006, 4",
                    fields.len()
                ),
            )
        }
    }
    Ok(())
}

fn apply_embl_header(lines: &[(String, String, usize)], record: &mut Record) -> Parsed<()> {
    let joined = |code: &str| {
        let data: Vec<String> = lines
            .iter()
            .filter(|(c, _, _)| c == code)
            .map(|(_, data, _)| data.clone())
            .collect();
        join_words(&data)
    };
    for accession in split_list(&joined("AC")) {
        if !record.accessions.contains(&accession) {
            record.accessions.push(accession);
        }
    }
    record.description = joined("DE");
    record.keywords = split_list(&joined("KW"));
    record.contig = joined("CO").split_whitespace().collect();
    let mut comment: Vec<String> = Vec::new();
    let mut taxonomy = String::new();
    let mut organism = String::new();
    for (code, data, at) in lines {
        let text = data.trim();
        match code.as_str() {
            "AC" | "DE" | "KW" | "CO" => {}
            "SV" => record.version = split_version(text).1,
            "DT" => {
                // The last DT line dates this version; keep them all too.
                record.date = text.split(' ').next().unwrap_or("").to_string();
                push_line(&mut record.other, "dates", text);
            }
            // A second organism (a hybrid or a fusion) comes after the first
            // one's lineage.
            "OS" if !taxonomy.is_empty() => push_line(&mut record.other, "other_organism", text),
            "OS" => append(&mut organism, text),
            "OC" if record.other.iter().any(|(k, _)| k == "other_organism") => {
                push_line(&mut record.other, "other_organism", text);
            }
            "OC" => append(&mut taxonomy, text),
            "OG" => push_line(&mut record.other, "organelle", text),
            "PR" => {
                for project in text.split(';').map(str::trim).filter(|p| !p.is_empty()) {
                    record.dbxrefs.push(project.to_string());
                }
            }
            "DR" => {
                let fields: Vec<&str> = text
                    .trim_end_matches('.')
                    .split(';')
                    .map(str::trim)
                    .collect();
                if let [database, value, rest @ ..] = fields.as_slice() {
                    record.dbxrefs.push(format!("{database}:{value}"));
                    if rest.iter().any(|r| !r.is_empty()) {
                        push_line(&mut record.other, "dr", text);
                    }
                }
            }
            "CC" => comment.push(data.clone()),
            "RN" => record.references.push(Reference {
                number: text
                    .trim_matches(|c| matches!(c, '[' | ']' | ' '))
                    .parse()
                    .ok(),
                ..Reference::default()
            }),
            "RC" | "RP" | "RX" | "RG" | "RA" | "RT" | "RL" => {
                let Some(reference) = record.references.last_mut() else {
                    return bad(*at, format!("the {code} line comes before any RN line"));
                };
                match code.as_str() {
                    "RC" => append(&mut reference.remark, text),
                    "RP" => reference.ranges.extend(reference_ranges(text)),
                    "RG" => append(&mut reference.consortium, text),
                    "RA" => append(&mut reference.authors, text),
                    "RT" => append(&mut reference.title, text),
                    "RL" => append(&mut reference.journal, text),
                    _ => {
                        let (database, value) = text
                            .trim_end_matches('.')
                            .split_once(';')
                            .unwrap_or((text, ""));
                        match database.trim() {
                            "PUBMED" => reference.pubmed = value.trim().to_string(),
                            "MEDLINE" => reference.medline = value.trim().to_string(),
                            other => {
                                append(&mut reference.remark, &format!("{other}:{}", value.trim()))
                            }
                        }
                    }
                }
            }
            other => push_line(&mut record.other, &other.to_ascii_lowercase(), text),
        }
    }
    for reference in &mut record.references {
        for field in [&mut reference.authors, &mut reference.title] {
            *field = field.trim_end_matches(';').trim().to_string();
        }
        let bare = reference
            .title
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .map(str::to_string);
        if let Some(title) = bare {
            reference.title = title;
        }
    }
    record.organism = not_dot(organism);
    record.taxonomy = split_list(&taxonomy);
    (record.comment, record.structured_comment) = take_structured(&comment);
    Ok(())
}

/// Add a line to wrapped text.
fn append(text: &mut String, line: &str) {
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(line);
}

/// Add a line to the entry `key`, keeping lines apart.
fn push_line(other: &mut Vec<(String, String)>, key: &str, line: &str) {
    match other.iter_mut().find(|(k, _)| k == key) {
        Some((_, value)) => {
            value.push('\n');
            value.push_str(line);
        }
        None => other.push((key.to_string(), line.to_string())),
    }
}
