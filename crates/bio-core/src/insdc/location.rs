//! Feature locations, as the INSDC Feature Table Definition (section 3.4)
//! writes them: `join(1..5,8..9)`, `complement(<5..20)`, `12^13`...

/// One end of a feature part. The numbers are those in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Position {
    Exact(i64),
    /// `<5`: the feature begins before the first position given.
    Before(i64),
    /// `>20`: the feature ends after the last position given.
    After(i64),
    /// `(5.9)`: one unknown position from 5 to 9.
    Within(i64, i64),
    /// `one-of(5,8,11)`.
    OneOf(Vec<i64>),
    /// An end of `12^13`, the gap between two neighbouring positions.
    Between(i64),
}

impl Position {
    fn lowest(&self) -> i64 {
        match self {
            Self::Exact(n) | Self::Before(n) | Self::After(n) | Self::Between(n) => *n,
            Self::Within(a, _) => *a,
            Self::OneOf(all) => all.iter().copied().min().unwrap_or(1),
        }
    }

    fn highest(&self) -> i64 {
        match self {
            Self::Exact(n) | Self::Before(n) | Self::After(n) | Self::Between(n) => *n,
            Self::Within(_, b) => *b,
            Self::OneOf(all) => all.iter().copied().max().unwrap_or(1),
        }
    }

    /// The name of this kind of position, as a record carries it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Exact(_) => "exact",
            Self::Before(_) => "before",
            Self::After(_) => "after",
            Self::Within(..) => "within",
            Self::OneOf(_) => "one_of",
            Self::Between(_) => "between",
        }
    }

    fn is_open(&self) -> bool {
        matches!(self, Self::Before(_) | Self::After(_))
    }
}

/// A contiguous piece of a feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The other sequence this piece lies on (`J00194.1:5..20`), if not the
    /// record's own.
    pub reference: Option<String>,
    pub start: Position,
    pub end: Position,
    pub minus: bool,
    /// Written as `5.9`: a single base whose place is not known.
    pub unknown_base: bool,
}

impl Part {
    /// First position covered, 1-based. Where the file gives a choice, the
    /// one that makes the part longest.
    pub fn first(&self) -> i64 {
        self.start.lowest()
    }

    /// Last position covered, 1-based and included.
    pub fn last(&self) -> i64 {
        self.end.highest()
    }

    pub fn is_between(&self) -> bool {
        matches!(self.start, Position::Between(_))
    }
}

/// How the pieces of a location belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Join,
    Order,
    Bond,
}

impl Operator {
    pub fn name(self) -> &'static str {
        match self {
            Self::Join => "join",
            Self::Order => "order",
            Self::Bond => "bond",
        }
    }
}

/// A feature's location: its pieces in reading order, so that
/// `complement(join(1..5,8..9))` has 8..9 first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub operator: Option<Operator>,
    pub parts: Vec<Part>,
}

impl Location {
    /// Lowest and highest position on the record's own sequence, or on the
    /// others when no piece lies on it.
    pub fn span(&self) -> (i64, i64) {
        let own = self.parts.iter().any(|p| p.reference.is_none());
        let parts = || {
            self.parts
                .iter()
                .filter(move |p| !own || p.reference.is_none())
        };
        (
            parts().map(Part::first).min().unwrap_or(0),
            parts().map(Part::last).max().unwrap_or(0),
        )
    }

    /// `+`, `-`, or `.` when the pieces lie on both strands.
    pub fn strand(&self) -> &'static str {
        let plus = self.parts.iter().any(|p| !p.minus);
        let minus = self.parts.iter().any(|p| p.minus);
        match (plus, minus) {
            (true, true) => ".",
            (false, true) => "-",
            _ => "+",
        }
    }

    /// Whether the feature runs past an end it is given (`<` or `>`).
    pub fn is_partial(&self) -> bool {
        self.parts
            .iter()
            .any(|p| p.start.is_open() || p.end.is_open())
    }

    /// Whether the first base read is the feature's true beginning.
    pub fn starts_exactly(&self) -> bool {
        self.parts.first().is_some_and(|p| {
            let end = if p.minus { &p.end } else { &p.start };
            !end.is_open()
        })
    }
}

/// Deeper nesting than any real location has, and shallow enough that no
/// input can exhaust the stack.
const MAX_DEPTH: usize = 32;

/// Read a location. `length` and `circular` describe the sequence: on a
/// circular one, `110..9` runs through the origin.
pub fn parse_location(text: &str, length: Option<i64>, circular: bool) -> Result<Location, String> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Err("the feature has no location".into());
    }
    let wrap = length.filter(|_| circular);
    let (operator, parts) = nested(&compact, wrap, 0)
        .map_err(|reason| format!("cannot read the location '{compact}': {reason}"))?;
    Ok(Location { operator, parts })
}

type Nested = (Option<Operator>, Vec<Part>);

fn nested(text: &str, wrap: Option<i64>, depth: usize) -> Result<Nested, String> {
    if depth > MAX_DEPTH {
        return Err("it is nested too deeply".into());
    }
    if let Some(inner) = call_body(text, "complement")? {
        let (operator, mut parts) = nested(inner, wrap, depth + 1)?;
        parts.reverse();
        for part in &mut parts {
            part.minus = !part.minus;
        }
        return Ok((operator, parts));
    }
    for operator in [Operator::Join, Operator::Order, Operator::Bond] {
        if let Some(inner) = call_body(text, operator.name())? {
            let mut parts = Vec::new();
            for piece in split_commas(inner) {
                parts.extend(nested(piece, wrap, depth + 1)?.1);
            }
            return Ok(((parts.len() > 1).then_some(operator), parts));
        }
    }
    simple(text, wrap)
}

/// A location without an operator: `5`, `5..20`, `12^13`, `J00194.1:5..20`.
fn simple(text: &str, wrap: Option<i64>) -> Result<Nested, String> {
    let (reference, range) = match text.rsplit_once(':') {
        Some((name, _)) if name.is_empty() || name.contains(['(', ')', ',']) => {
            return Err(format!("'{name}' is not a sequence name"))
        }
        Some((name, range)) => (Some(name.to_string()), range),
        None => (None, text),
    };
    let part = |start, end| Part {
        reference: reference.clone(),
        start,
        end,
        minus: false,
        unknown_base: false,
    };
    if let Some((left, right)) = range.split_once('^') {
        let (left, right) = (number(left)?, number(right)?);
        if right != left + 1 && !(right == 1 && wrap == Some(left)) {
            return Err(format!("{left} and {right} are not neighbours"));
        }
        let between = part(Position::Between(left), Position::Between(right));
        return Ok((None, vec![between]));
    }
    let Some((left, right)) = range.split_once("..") else {
        // One position. `5.9` without `..` is one base somewhere in 5 to 9.
        let place = position(range)?;
        let mut single = part(place.clone(), place.clone());
        single.unknown_base = matches!(place, Position::Within(..) | Position::OneOf(_));
        return Ok((None, vec![single]));
    };
    let (start, end) = (position(left)?, position(right)?);
    if start.lowest() <= end.highest() {
        return Ok((None, vec![part(start, end)]));
    }
    // Some programs write a feature through the origin of a circular
    // sequence as 110..9 rather than join(110..120,1..9).
    match wrap {
        Some(length) if reference.is_none() && start.lowest() <= length => Ok((
            Some(Operator::Join),
            vec![
                part(start, Position::Exact(length)),
                part(Position::Exact(1), end),
            ],
        )),
        _ => Err(format!(
            "it starts at {} after it ends at {}",
            start.lowest(),
            end.highest()
        )),
    }
}

/// The inside of `name(...)`, if `text` is that call.
fn call_body<'a>(text: &'a str, name: &str) -> Result<Option<&'a str>, String> {
    let Some(head) = text.get(..name.len()) else {
        return Ok(None);
    };
    if !head.eq_ignore_ascii_case(name) || text.as_bytes().get(name.len()) != Some(&b'(') {
        return Ok(None);
    }
    let body = &text[name.len() + 1..];
    let mut depth = 1usize;
    for (i, b) in body.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return if i + 1 == body.len() {
                Ok(Some(&body[..i]))
            } else {
                Err(format!("there is text after {name}(...)"))
            };
        }
    }
    Err(format!("{name}( has no closing bracket"))
}

/// Split at the commas outside any brackets.
fn split_commas(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut depth, mut from) = (0i32, 0);
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                pieces.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    pieces.push(&text[from..]);
    pieces
}

fn number(text: &str) -> Result<i64, String> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("'{text}' is not a position"));
    }
    match text.parse::<i64>() {
        Ok(0) => Err("positions count from 1, not 0".into()),
        // Leaves room to add and subtract without overflow.
        Ok(n) if n < i64::MAX / 4 => Ok(n),
        _ => Err(format!("'{text}' is too large for a position")),
    }
}

fn position(text: &str) -> Result<Position, String> {
    if let Some(rest) = text.strip_prefix('<') {
        return Ok(Position::Before(number(rest)?));
    }
    if let Some(rest) = text.strip_prefix('>') {
        return Ok(Position::After(number(rest)?));
    }
    if let Some(inner) = call_body(text, "one-of")? {
        let choices = split_commas(inner).into_iter().map(number);
        return Ok(Position::OneOf(choices.collect::<Result<_, _>>()?));
    }
    let bare = text
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'))
        .unwrap_or(text);
    let Some((a, b)) = bare.split_once('.') else {
        return Ok(Position::Exact(number(bare)?));
    };
    let (a, b) = (number(a)?, number(b)?);
    if a > b {
        return Err(format!("{a} is after {b}"));
    }
    Ok(Position::Within(a, b))
}

// ── Sequences of features ────────────────────────────────────────────

/// The bases or residues of `location`, read along its strand. `others`
/// looks up another sequence by name for the parts that lie on one.
pub fn extract(
    sequence: &str,
    location: &Location,
    rna: bool,
    others: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let mut out = String::new();
    for part in &location.parts {
        if part.is_between() {
            continue;
        }
        let fetched;
        let source: &str = match &part.reference {
            None => sequence,
            Some(name) => {
                fetched = others(name).ok_or_else(|| {
                    format!(
                        "part of it lies on another sequence, {name}; give that sequence as \
                         {{references: {{\"{name}\": ...}}}}"
                    )
                })?;
                &fetched
            }
        };
        let (first, last) = (part.first(), part.last());
        if part.unknown_base {
            return Err(format!(
                "it is one base at an unknown place from {first} to {last}"
            ));
        }
        let piece = usize::try_from(first - 1)
            .ok()
            .zip(usize::try_from(last).ok())
            .and_then(|(from, to)| source.get(from..to))
            .ok_or_else(|| {
                format!(
                    "{first}..{last} is outside the sequence, which has {} letters",
                    source.len()
                )
            })?;
        match (part.minus, rna) {
            (false, _) => out.push_str(piece),
            (true, true) => out.push_str(&crate::seq_ops::reverse_complement_rna(piece)),
            (true, false) => out.push_str(&crate::seq_ops::reverse_complement_dna(piece)),
        }
    }
    Ok(out)
}

/// Where each letter of the extracted feature lies on the record: its
/// 1-based position, or `None` for a letter of another sequence.
pub fn feature_positions(location: &Location) -> Vec<Option<i64>> {
    let mut out = Vec::new();
    for part in &location.parts {
        if part.is_between() || part.unknown_base {
            continue;
        }
        let own = part.reference.is_none();
        let range = part.first()..=part.last();
        if part.minus {
            out.extend(range.rev().map(|n| own.then_some(n)));
        } else {
            out.extend(range.map(|n| own.then_some(n)));
        }
    }
    out
}

/// One `/transl_except=(pos:213..215,aa:Sec)`: a position in the codon and
/// the residue the codon makes.
pub fn parse_transl_except(text: &str) -> Result<(i64, char), String> {
    let wrong = || format!("cannot read /transl_except={text}");
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let inner = compact
        .strip_prefix("(pos:")
        .and_then(|t| t.strip_suffix(')'))
        .ok_or_else(wrong)?;
    let (place, residue) = inner.rsplit_once(",aa:").ok_or_else(wrong)?;
    let location = parse_location(place, None, false).map_err(|_| wrong())?;
    let first = location.parts.first().map(Part::first).ok_or_else(wrong)?;
    Ok((first, residue_letter(residue).ok_or_else(wrong)?))
}

/// The one-letter code of a residue, by the feature table's name for it
/// (Feature Table Definition, section 7.4.3).
fn residue_letter(name: &str) -> Option<char> {
    Some(match name.to_ascii_lowercase().as_str() {
        "ala" => 'A',
        "arg" => 'R',
        "asn" => 'N',
        "asp" => 'D',
        "asx" => 'B',
        "cys" => 'C',
        "gln" => 'Q',
        "glu" => 'E',
        "glx" => 'Z',
        "gly" => 'G',
        "his" => 'H',
        "ile" => 'I',
        "leu" => 'L',
        "lys" => 'K',
        "met" => 'M',
        "phe" => 'F',
        "pro" => 'P',
        "pyl" => 'O',
        "sec" => 'U',
        "ser" => 'S',
        "thr" => 'T',
        "trp" => 'W',
        "tyr" => 'Y',
        "val" => 'V',
        "xle" => 'J',
        "term" => '*',
        "other" | "xaa" => 'X',
        _ => return None,
    })
}
