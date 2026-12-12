//! Model formulas, read once for every model: `y ~ a + b` as text, and the
//! literal `~y ~ a + b`.
//!
//! The operators are R's: `+`, `:` (interaction), `*` (both and their
//! interaction), `/` (nesting), `-` (leave a term out) and `- 1` or `0 +` for
//! no intercept. A term that cannot be read is an error. It is never dropped,
//! which would fit a smaller model than the one written down.

use bl_core::ast::{BinaryOp, Expr, UnaryOp};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::span::Spanned;
use bl_core::value::{Table, Value};
use std::collections::{HashMap, HashSet};

fn bad(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::TypeError, message, None)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Name(String),
    Num(String),
    Op(char),
    Bar,
    DoubleBar,
}

#[derive(Clone, Debug)]
pub(crate) enum Node {
    Name(String),
    Num(String),
    Call(String, Vec<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Neg(Box<Node>),
    Bar(Box<Node>, Box<Node>, bool),
    Paren(Box<Node>),
}

/// The fixed part of a formula, or the left side of a random term: whether
/// there is an intercept, and the terms, each a list of column names.
#[derive(Clone, Debug)]
pub(crate) struct TermSet {
    pub(crate) intercept: bool,
    pub(crate) terms: Vec<Vec<String>>,
}

pub(crate) fn tokenize(text: &str, func: &str) -> Result<Vec<Tok>> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '|' {
            if chars.get(i + 1) == Some(&'|') {
                tokens.push(Tok::DoubleBar);
                i += 2;
            } else {
                tokens.push(Tok::Bar);
                i += 1;
            }
        } else if "+-*/:(),".contains(c) {
            tokens.push(Tok::Op(c));
            i += 1;
        } else if c == '`' {
            let end = chars[i + 1..]
                .iter()
                .position(|&d| d == '`')
                .ok_or_else(|| bad(format!("{func}(): a `quoted` column name is not closed")))?;
            tokens.push(Tok::Name(chars[i + 1..i + 1 + end].iter().collect()));
            i += end + 2;
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            tokens.push(Tok::Num(chars[start..i].iter().collect()));
        } else if c.is_alphanumeric() || c == '_' || c == '.' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            tokens.push(Tok::Name(chars[start..i].iter().collect()));
        } else {
            return Err(bad(format!(
                "{func}(): unexpected '{c}' in the formula \"{text}\""
            )));
        }
    }
    Ok(tokens)
}

pub(crate) struct Parser<'a> {
    pub(crate) tokens: Vec<Tok>,
    pub(crate) at: usize,
    pub(crate) func: &'a str,
    pub(crate) text: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<Tok> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    pub(crate) fn error(&self, what: &str) -> BioLangError {
        bad(format!("{}(): formula \"{}\" {what}", self.func, self.text))
    }

    pub(crate) fn bar(&mut self) -> Result<Node> {
        let left = self.sum()?;
        match self.peek() {
            Some(Tok::Bar) | Some(Tok::DoubleBar) => {
                let double = matches!(self.next(), Some(Tok::DoubleBar));
                let right = self.sum()?;
                Ok(Node::Bar(Box::new(left), Box::new(right), double))
            }
            _ => Ok(left),
        }
    }

    pub(crate) fn sum(&mut self) -> Result<Node> {
        let mut node = if self.peek() == Some(&Tok::Op('-')) {
            self.next();
            Node::Neg(Box::new(self.product()?))
        } else {
            self.product()?
        };
        while let Some(Tok::Op(c @ ('+' | '-'))) = self.peek().cloned() {
            self.next();
            let right = self.product()?;
            node = Node::Bin(c, Box::new(node), Box::new(right));
        }
        Ok(node)
    }

    fn product(&mut self) -> Result<Node> {
        let mut node = self.interaction()?;
        while let Some(Tok::Op(c @ ('*' | '/'))) = self.peek().cloned() {
            self.next();
            let right = self.interaction()?;
            node = Node::Bin(c, Box::new(node), Box::new(right));
        }
        Ok(node)
    }

    fn interaction(&mut self) -> Result<Node> {
        let mut node = self.primary()?;
        while self.peek() == Some(&Tok::Op(':')) {
            self.next();
            let right = self.primary()?;
            node = Node::Bin(':', Box::new(node), Box::new(right));
        }
        Ok(node)
    }

    fn primary(&mut self) -> Result<Node> {
        match self.next() {
            Some(Tok::Name(name)) => {
                if self.peek() != Some(&Tok::Op('(')) {
                    return Ok(Node::Name(name));
                }
                self.next();
                let mut args = Vec::new();
                loop {
                    args.push(self.bar()?);
                    match self.next() {
                        Some(Tok::Op(',')) => continue,
                        Some(Tok::Op(')')) => break,
                        _ => return Err(self.error(&format!("has an unclosed {name}("))),
                    }
                }
                Ok(Node::Call(name, args))
            }
            Some(Tok::Num(number)) => Ok(Node::Num(number)),
            Some(Tok::Op('(')) => {
                let inner = self.bar()?;
                match self.next() {
                    Some(Tok::Op(')')) => Ok(Node::Paren(Box::new(inner))),
                    _ => Err(self.error("has an unclosed '('")),
                }
            }
            Some(other) => Err(self.error(&format!(
                "has {} where a column name belongs",
                match other {
                    Tok::Op(c) => format!("'{c}'"),
                    Tok::Bar => "'|'".into(),
                    Tok::DoubleBar => "'||'".into(),
                    Tok::Name(n) | Tok::Num(n) => format!("'{n}'"),
                }
            ))),
            None => Err(self.error("ends where a column name belongs")),
        }
    }
}

type Expansion = (Terms, Option<bool>);

pub(crate) fn same_term(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|name| b.contains(name))
}

/// More terms than this are a slip, such as `a * b * ... * r`, which doubles
/// them with every column.
const MOST_TERMS: usize = 10_000;

/// Terms in the order they come, none of them twice.
#[derive(Clone, Default)]
pub(crate) struct Terms {
    list: Vec<Vec<String>>,
    seen: HashSet<Vec<String>>,
}

impl Terms {
    fn one(term: Vec<String>) -> Self {
        let mut out = Self::default();
        out.push(term);
        out
    }

    /// The same for the columns in any order.
    fn key(term: &[String]) -> Vec<String> {
        let mut key = term.to_vec();
        key.sort_unstable();
        key
    }

    fn contains(&self, term: &[String]) -> bool {
        self.seen.contains(&Self::key(term))
    }

    fn push(&mut self, term: Vec<String>) {
        if self.seen.insert(Self::key(&term)) {
            self.list.push(term);
        }
    }

    fn union(mut self, right: Self) -> Self {
        for term in right.list {
            self.push(term);
        }
        self
    }

    fn without(self, removed: &Self) -> Self {
        let mut out = Self::default();
        for term in self.list {
            if !removed.contains(&term) {
                out.push(term);
            }
        }
        out
    }

    /// Every term of `left` with every one of `right`.
    fn product(left: &Self, right: &Self, func: &str) -> Result<Self> {
        if left.list.len().saturating_mul(right.list.len()) > MOST_TERMS {
            return Err(bad(format!(
                "{func}(): the formula stands for more than {MOST_TERMS} terms, as a * b * c gives every combination of its columns; write the interactions you want, such as a + b + c + a:b"
            )));
        }
        let mut out = Self::default();
        for a in &left.list {
            for b in &right.list {
                let mut merged = a.clone();
                for name in b {
                    if !merged.contains(name) {
                        merged.push(name.clone());
                    }
                }
                out.push(merged);
            }
        }
        Ok(out)
    }
}

pub(crate) fn expand(node: &Node, func: &str) -> Result<Expansion> {
    match node {
        Node::Name(name) => Ok((Terms::one(vec![name.clone()]), None)),
        Node::Num(number) => match number.as_str() {
            "1" => Ok((Terms::default(), Some(true))),
            "0" => Ok((Terms::default(), Some(false))),
            other => Err(bad(format!(
                "{func}(): the number {other} in a formula means nothing; 1 adds the intercept and 0 removes it"
            ))),
        },
        Node::Paren(inner) => expand(inner, func),
        Node::Bin('+', left, right) => {
            let (a, ia) = expand(left, func)?;
            let (b, ib) = expand(right, func)?;
            Ok((a.union(b), ib.or(ia)))
        }
        Node::Bin('-', left, right) => {
            let (a, ia) = expand(left, func)?;
            match right.as_ref() {
                Node::Num(n) if n == "1" => Ok((a, Some(false))),
                Node::Num(n) if n == "0" => Ok((a, Some(true))),
                other => {
                    let (b, _) = expand(other, func)?;
                    Ok((a.without(&b), ia))
                }
            }
        }
        Node::Neg(inner) => match inner.as_ref() {
            Node::Num(n) if n == "1" => Ok((Terms::default(), Some(false))),
            Node::Num(n) if n == "0" => Ok((Terms::default(), Some(true))),
            _ => Ok((Terms::default(), None)),
        },
        Node::Bin(op @ (':' | '*' | '/'), left, right) => {
            let (a, ia) = expand(left, func)?;
            let (b, ib) = expand(right, func)?;
            if ia.is_some() || ib.is_some() {
                return Err(bad(format!(
                    "{func}(): 0 and 1 cannot be multiplied or crossed in a formula"
                )));
            }
            Ok((
                match op {
                    ':' => Terms::product(&a, &b, func)?,
                    '*' => {
                        let product = Terms::product(&a, &b, func)?;
                        a.union(b).union(product)
                    }
                    _ => {
                        let mut all = Vec::new();
                        for term in &a.list {
                            for name in term {
                                if !all.contains(name) {
                                    all.push(name.clone());
                                }
                            }
                        }
                        let product = Terms::product(&Terms::one(all), &b, func)?;
                        a.union(product)
                    }
                },
                None,
            ))
        }
        Node::Bar(..) => Err(bad(format!(
            "{func}(): a random term such as (1 | g) must be added to the formula on its own, not inside another term"
        ))),
        Node::Call(name, args) if name == "factor" => match args.as_slice() {
            [Node::Name(column)] => Ok((Terms::one(vec![format!("factor({column})")]), None)),
            _ => Err(bad(format!(
                "{func}(): factor() in a formula takes one column name, not {}; name a reference category with {{reference: {{column: category}}}}",
                written(node)
            ))),
        },
        Node::Call(name, _) if name == "C" || name == "as.factor" => Err(bad(format!(
            "{func}(): write {} in a formula as factor(column)",
            written(node)
        ))),
        Node::Call(..) => Err(bad(format!(
            "{func}(): {} inside a formula is not supported; add the transformed values as a column first",
            written(node)
        ))),
        Node::Bin(op, _, _) => Err(bad(format!(
            "{func}(): '{op}' is not a formula operator here"
        ))),
    }
}

/// The place of each column in the formula.
fn names_in_order(node: &Node, out: &mut HashMap<String, usize>) {
    let mut add = |name: String| {
        let next = out.len();
        out.entry(name).or_insert(next);
    };
    match node {
        Node::Name(name) => add(name.clone()),
        Node::Num(_) => {}
        Node::Call(name, args) if name == "factor" => {
            if let [Node::Name(column)] = args.as_slice() {
                add(format!("factor({column})"));
            }
        }
        Node::Call(_, args) => args.iter().for_each(|a| names_in_order(a, out)),
        Node::Bin(_, a, b) | Node::Bar(a, b, _) => {
            names_in_order(a, out);
            names_in_order(b, out);
        }
        Node::Neg(a) | Node::Paren(a) => names_in_order(a, out),
    }
}

/// Terms as R's `terms()` orders them: by the number of columns in the term,
/// then as written; the columns of an interaction in the order the formula
/// first names them.
pub(crate) fn term_set(parts: &[(bool, Node)], func: &str) -> Result<TermSet> {
    let mut intercept = true;
    let mut terms = Terms::default();
    let mut order = HashMap::new();
    for (positive, node) in parts {
        names_in_order(node, &mut order);
        if *positive {
            let (expanded, flag) = expand(node, func)?;
            terms = terms.union(expanded);
            if let Some(flag) = flag {
                intercept = flag;
            }
        } else {
            match node {
                Node::Num(n) if n == "1" => intercept = false,
                Node::Num(n) if n == "0" => intercept = true,
                other => {
                    let (removed, _) = expand(other, func)?;
                    terms = terms.without(&removed);
                }
            }
        }
    }
    let mut terms = terms.list;
    let rank = |name: &String| order.get(name).copied().unwrap_or(usize::MAX);
    for term in &mut terms {
        term.sort_by_key(rank);
    }
    terms.sort_by_key(|t| t.len());
    Ok(TermSet { intercept, terms })
}

// ---------------------------------------------------------------------------
// Formulas without random terms: lm and glm
// ---------------------------------------------------------------------------

/// A node as it would be typed, for messages.
fn written(node: &Node) -> String {
    match node {
        Node::Name(name) | Node::Num(name) => name.clone(),
        Node::Call(name, args) => format!(
            "{name}({})",
            args.iter().map(written).collect::<Vec<_>>().join(", ")
        ),
        Node::Bin(op @ ('+' | '-' | '*' | '/'), a, b) => {
            format!("{} {op} {}", written(a), written(b))
        }
        Node::Bin(op, a, b) => format!("{}{op}{}", written(a), written(b)),
        Node::Neg(inner) => format!("-{}", written(inner)),
        Node::Bar(a, b, double) => {
            format!(
                "{} {} {}",
                written(a),
                if *double { "||" } else { "|" },
                written(b)
            )
        }
        Node::Paren(inner) => format!("({})", written(inner)),
    }
}

/// A formula literal's expression as the same tree the text gives.
fn from_expression(expr: &Spanned<Expr>, func: &str) -> Result<Node> {
    let part = |expr: &Spanned<Expr>| from_expression(expr, func);
    Ok(match &expr.node {
        Expr::Ident(name) => Node::Name(name.clone()),
        Expr::Int(number) => Node::Num(number.to_string()),
        Expr::Binary { op, left, right } => {
            let (a, b) = (Box::new(part(left)?), Box::new(part(right)?));
            match op {
                BinaryOp::Add => Node::Bin('+', a, b),
                BinaryOp::Sub => Node::Bin('-', a, b),
                BinaryOp::Mul => Node::Bin('*', a, b),
                BinaryOp::Div => Node::Bin('/', a, b),
                _ => {
                    return Err(bad(format!(
                        "{func}(): '{} {op} {}' is not a formula term; add the computed values as a column and name the column",
                        written(&a),
                        written(&b)
                    )))
                }
            }
        }
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
        } => Node::Neg(Box::new(part(expr)?)),
        Expr::Call { callee, args } => {
            let Expr::Ident(name) = &callee.node else {
                return Err(bad(format!(
                    "{func}(): a formula can hold column names, and this one calls something else; add the values as a column and name the column"
                )));
            };
            let mut args: Vec<Node> = args
                .iter()
                .map(|arg| part(&arg.value))
                .collect::<Result<_>>()?;
            // How the parser holds `a:b`, which is no expression elsewhere.
            if name == "__interaction" && args.len() == 2 {
                let b = args.pop().expect("two");
                let a = args.pop().expect("two");
                Node::Bin(':', Box::new(a), Box::new(b))
            } else {
                Node::Call(name.clone(), args)
            }
        }
        Expr::Str(text) => {
            return Err(bad(format!(
                "{func}(): write the column {text} in a formula without quotes, or the whole formula as text with the name in backticks"
            )))
        }
        _ => {
            return Err(bad(format!(
                "{func}(): a formula can hold only column names, factor(column) and + : * / - between them; add anything computed as a column and name the column"
            )))
        }
    })
}

/// The two sides of a formula: the outcome, and the right side when there is
/// one. Text and literal formulas give the same tree.
fn sides(formula: &Value, table: &Table, func: &str) -> Result<(Node, Option<Node>)> {
    match formula {
        Value::Formula(inner) => match &inner.node {
            // `~y ~ x` is parsed as `~(y - ~x)`: see parse_formula in bl-parser.
            Expr::Binary {
                op: BinaryOp::Sub,
                left,
                right,
            } if matches!(right.node, Expr::Formula(_)) => {
                let Expr::Formula(right) = &right.node else {
                    unreachable!()
                };
                Ok((
                    from_expression(left, func)?,
                    Some(from_expression(right, func)?),
                ))
            }
            _ => Ok((from_expression(inner, func)?, None)),
        },
        Value::Str(text) => {
            let body = text.trim();
            let body = body.strip_prefix('~').unwrap_or(body);
            let parts: Vec<&str> = body.split('~').collect();
            if parts.len() > 2 {
                return Err(bad(format!(
                    "{func}(): formula \"{text}\" has more than one '~'"
                )));
            }
            let side = |part: &str| -> Result<Node> {
                let quoted = quote_columns(part, table);
                let mut parser = Parser {
                    tokens: tokenize(&quoted, func)?,
                    at: 0,
                    func,
                    text,
                };
                if parser.tokens.is_empty() {
                    return Err(bad(format!(
                        "{func}(): formula \"{text}\" needs the outcome before the '~' and at least one predictor after it, as in \"y ~ x1 + x2\""
                    )));
                }
                let node = parser.bar()?;
                if parser.at != parser.tokens.len() {
                    return Err(parser.error(
                        "could not be read to the end; put + between the column names, and backticks around a name with spaces or signs in it",
                    ));
                }
                Ok(node)
            };
            let outcome = side(parts[0])?;
            let right = parts.get(1).map(|part| side(part)).transpose()?;
            Ok((outcome, right))
        }
        _ => Err(bad(format!("{func}(): expected a formula"))),
    }
}

/// `text` with each part between plus signs that is the name of a column in
/// backticks, so a column such as `body mass` or `log2-fc` can be written
/// as it is.
fn quote_columns(text: &str, table: &Table) -> String {
    if text.contains('`') {
        return text.to_string();
    }
    let plain = |name: &str| {
        name.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    };
    text.split('+')
        .map(|part| {
            let name = part.trim();
            if table.col_index(name).is_some() && !plain(name) {
                format!(" `{name}` ")
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// The sum of columns, halved again and again, so that it is not as deep as
/// there are columns.
fn sum_of(names: &[String]) -> Option<Node> {
    match names {
        [] => None,
        [name] => Some(Node::Name(name.clone())),
        _ => {
            let (left, right) = names.split_at(names.len() / 2);
            Some(Node::Bin(
                '+',
                Box::new(sum_of(left)?),
                Box::new(sum_of(right)?),
            ))
        }
    }
}

/// `.` as every column but the outcome.
fn fill_dot(node: Node, others: &[String]) -> Node {
    let fill = |node: Box<Node>| Box::new(fill_dot(*node, others));
    match node {
        Node::Name(name) if name == "." => {
            sum_of(others).map_or(Node::Name(".".into()), |sum| Node::Paren(Box::new(sum)))
        }
        Node::Bin(op, a, b) => Node::Bin(op, fill(a), fill(b)),
        Node::Neg(a) => Node::Neg(fill(a)),
        Node::Paren(a) => Node::Paren(fill(a)),
        other => other,
    }
}

/// Refuse a `- term` that takes nothing away: it is a typing mistake, or
/// meant as arithmetic.
fn check_removals(node: &Node, func: &str) -> Result<()> {
    let nothing = |removed: &Node| {
        bad(format!(
            "{func}(): '- {0}' in the formula takes away a term that is not in it; for a difference, add it as a column and name the column",
            written(removed)
        ))
    };
    match node {
        Node::Bin('-', left, right) if !matches!(right.as_ref(), Node::Num(_)) => {
            let (there, _) = expand(left, func)?;
            let (removed, _) = expand(right, func)?;
            if removed.list.is_empty() || removed.list.iter().any(|term| !there.contains(term)) {
                return Err(nothing(right));
            }
            check_removals(left, func)
        }
        Node::Neg(inner) if !matches!(inner.as_ref(), Node::Num(_)) => Err(nothing(inner)),
        Node::Bin(_, left, right) => {
            check_removals(left, func)?;
            check_removals(right, func)
        }
        Node::Neg(inner) | Node::Paren(inner) => check_removals(inner, func),
        _ => Ok(()),
    }
}

/// The outcome and the terms of a formula for `table`, as text or as a
/// literal. Nothing in it is passed over: what cannot be read is an error.
/// A formula of the outcome alone means every other column.
pub(crate) fn read(formula: &Value, table: &Table, func: &str) -> Result<(String, TermSet)> {
    let (outcome, right) = sides(formula, table, func)?;
    let response = match outcome {
        Node::Name(name) => name,
        Node::Bin(..) if right.is_none() => {
            return Err(bad(format!(
                "{func}(): the formula '{}' has no '~' between the outcome and the predictors; write it as ~y ~ x1 + x2 or \"y ~ x1 + x2\"",
                written(&outcome)
            )))
        }
        other => {
            return Err(bad(format!(
                "{func}(): the outcome before the '~' must be one column name, not '{}'; add it as a column and name the column",
                written(&other)
            )))
        }
    };
    if table.col_index(&response).is_none() {
        return Err(missing(&response));
    }
    let others: Vec<String> = table
        .columns
        .iter()
        .filter(|column| **column != response)
        .cloned()
        .collect();
    let right = fill_dot(right.unwrap_or_else(|| Node::Name(".".into())), &others);
    let terms = checked_terms(right, table, Some(&response), func)?;
    if terms.terms.is_empty() {
        return Err(bad(format!(
            "{func}(): the formula has no predictor column; it needs at least one, as in \"{response} ~ x\""
        )));
    }
    // Every term has a coefficient or more, so a table far wider than it is
    // long is refused before its columns are read.
    if terms.terms.len() > 1000 && terms.terms.len() >= table.rows.len() {
        return Err(bad(format!(
            "{func}(): need more observations than predictors; the formula has {} terms and the table {} rows",
            terms.terms.len(),
            table.rows.len()
        )));
    }
    Ok((response, terms))
}

/// The terms of a right side, every column in them known to be there.
fn checked_terms(
    right: Node,
    table: &Table,
    response: Option<&str>,
    func: &str,
) -> Result<TermSet> {
    check_removals(&right, func)?;
    let terms = term_set(&[(true, right)], func)?;
    let columns: HashSet<&str> = table.columns.iter().map(String::as_str).collect();
    for name in terms.terms.iter().flatten() {
        let column = crate::design::source(name).0;
        if response == Some(column) {
            return Err(bad(format!(
                "{func}(): column '{column}' is the outcome and cannot be a predictor too"
            )));
        }
        if !columns.contains(column) {
            return Err(missing(column));
        }
    }
    Ok(terms)
}

fn missing(name: &str) -> BioLangError {
    bad(format!("column '{name}' not found in table"))
}

/// The terms of a formula of predictors alone, such as `"~ batch + group"`.
pub(crate) fn read_predictors(formula: &Value, table: &Table, func: &str) -> Result<TermSet> {
    let (left, right) = match formula {
        Value::Str(text) if !text.trim_start().starts_with('~') => {
            return Err(bad(format!(
                "{func}(): the formula \"{text}\" must start with '~' and name only predictors, as in \"~ batch + group\""
            )))
        }
        other => sides(other, table, func)?,
    };
    if right.is_some() {
        return Err(bad(format!(
            "{func}(): the formula must name only predictors, as in \"~ batch + group\"; leave out what is before the second '~'"
        )));
    }
    checked_terms(fill_dot(left, &table.columns), table, None, func)
}
