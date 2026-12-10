//! Mixed-effects models: `lmer()` for numeric outcomes and `glmer()` for
//! binomial and Poisson outcomes, fitted the way lme4 fits them.
//!
//! The random effects are b = Λθ·u with u spherical. Λθ is block diagonal,
//! with one lower-triangular factor per random term, repeated for each level
//! of that term's grouping factor; θ holds those factors' entries. For a
//! given θ, a penalised least-squares problem gives the fixed effects β and
//! the conditional modes u. The profiled REML or ML criterion (lmer), or the
//! Laplace approximation to the marginal likelihood (glmer, after penalised
//! IRLS for u), is then minimised over θ (and β, for glmer) by a bounded
//! Nelder–Mead search, restarted until it stops improving.
//!
//! The random-effects system is factored by blocks: the grouping factor with
//! the most levels gives a block-diagonal leading part, and only the other
//! factors' effects form a dense matrix. One grouping factor, nested factors,
//! and crossed factors where the second is modest are all cheap.
//!
//! lmer reports Satterthwaite degrees of freedom and p-values for each fixed
//! effect, computed as lmerTest computes them: from the Hessian of the
//! deviance in (θ, σ) and the gradient of each coefficient's variance.
//! glmer reports Wald z tests with standard errors from the Hessian of the
//! Laplace deviance in (θ, β), as lme4 does.
//!
//! Formulas are lme4's: `y ~ x + (1 | g)`, `(x | g)` for correlated
//! intercepts and slopes, `(x || g)` for uncorrelated ones, `(1 | a/b)` for
//! nesting, `(1 | a:b)` for an interaction grouping, `a * b` and `a:b` for
//! fixed interactions, and `cbind(successes, failures)` for a binomial
//! outcome counted out of trials.

use std::collections::HashMap;

use bl_core::bio_core::stats_ops as dist;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};

use crate::stats::{category_key, numeric_cell, row_counts};

pub fn mixed_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![("lmer", Arity::Range(2, 3)), ("glmer", Arity::Range(2, 3))]
}

pub fn is_mixed_builtin(name: &str) -> bool {
    matches!(name, "lmer" | "glmer")
}

pub fn call_mixed_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "lmer" => builtin_lmer(args),
        "glmer" => builtin_glmer(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown mixed-model builtin '{name}'"),
            None,
        )),
    }
}

fn bad(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::TypeError, message, None)
}

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

fn formula_and_table<'a>(args: &'a [Value], func: &str) -> Result<(String, &'a Table)> {
    let text = match &args[0] {
        Value::Str(text) => text.as_str().to_string(),
        Value::Formula(_) => {
            return Err(bad(format!(
                "{func}(): write the formula as text, such as \"y ~ x + (1 | subject)\"; a ~ formula cannot hold random terms"
            )))
        }
        other => {
            return Err(bad(format!(
                "{func}() needs a formula as text and a Table, such as {func}(\"y ~ x + (1 | subject)\", data); got {}",
                other.type_of()
            )))
        }
    };
    let Value::Table(table) = &args[1] else {
        return Err(bad(format!(
            "{func}(): the second argument must be a Table, got {}",
            args[1].type_of()
        )));
    };
    Ok((text, table))
}

fn conf_level_option(value: &Value, func: &str) -> Result<f64> {
    match value {
        Value::Float(level) if *level > 0.0 && *level < 1.0 => Ok(*level),
        _ => Err(bad(format!(
            "{func}(): conf_level must be a number between 0 and 1, such as 0.95"
        ))),
    }
}

fn reference_option(value: &Value, func: &str) -> Result<RecordMap> {
    match value {
        Value::Record(choice) => Ok((**choice).clone()),
        other => Err(bad(format!(
            "{func}(): reference must be a record naming each column's reference category, such as {{arm: \"placebo\"}}; got {}",
            other.type_of()
        ))),
    }
}

fn builtin_lmer(args: Vec<Value>) -> Result<Value> {
    let func = "lmer";
    let (text, table) = formula_and_table(&args, func)?;
    let mut reml = true;
    let mut conf_level = 0.95;
    let mut references = None;
    match args.get(2) {
        None => {}
        Some(Value::Record(options)) => {
            for (key, value) in options.iter() {
                match (key.as_str(), value) {
                    ("reml", Value::Bool(flag)) => reml = *flag,
                    ("reml", other) => {
                        return Err(bad(format!(
                            "lmer(): reml must be true or false, got {}",
                            other.type_of()
                        )))
                    }
                    ("conf_level", value) => conf_level = conf_level_option(value, func)?,
                    ("reference", value) => references = Some(reference_option(value, func)?),
                    _ => {
                        return Err(bad(format!(
                            "lmer(): no option '{key}' (expected: reml, reference, conf_level)"
                        )))
                    }
                }
            }
        }
        Some(other) => {
            return Err(bad(format!(
            "lmer(): the third argument must be an options record such as {{reml: false}}, got {}",
            other.type_of()
        )))
        }
    }
    let spec = parse_formula(&text, func)?;
    let model = prepare(&spec, table, references.as_ref(), Family::Gaussian, func)?;
    let fit = fit_lmer(&model, reml);
    Ok(lmer_record(&text, &model, &fit, reml, conf_level))
}

fn builtin_glmer(args: Vec<Value>) -> Result<Value> {
    let func = "glmer";
    let (text, table) = formula_and_table(&args, func)?;
    let mut family = "binomial".to_string();
    let mut conf_level = 0.95;
    let mut references = None;
    match args.get(2) {
        None => {}
        Some(Value::Str(name)) => family = name.as_str().to_string(),
        Some(Value::Record(options)) => {
            for (key, value) in options.iter() {
                match (key.as_str(), value) {
                    ("family", Value::Str(name)) => family = name.as_str().to_string(),
                    ("family", other) => {
                        return Err(bad(format!(
                            "glmer(): family must be a name such as \"poisson\", got {}",
                            other.type_of()
                        )))
                    }
                    ("conf_level", value) => conf_level = conf_level_option(value, func)?,
                    ("reference", value) => references = Some(reference_option(value, func)?),
                    _ => {
                        return Err(bad(format!(
                            "glmer(): no option '{key}' (expected: family, reference, conf_level)"
                        )))
                    }
                }
            }
        }
        Some(other) => {
            return Err(bad(format!(
                "glmer(): the third argument must be a family name or an options record, got {}",
                other.type_of()
            )))
        }
    }
    let family = match family.as_str() {
        "binomial" | "logistic" => Family::Binomial,
        "poisson" => Family::Poisson,
        "gaussian" | "linear" => {
            return Err(bad(
                "glmer(): for a numeric outcome with normal errors use lmer()".into(),
            ))
        }
        other => {
            return Err(bad(format!(
                "glmer(): unknown family '{other}'; the families are binomial and poisson"
            )))
        }
    };
    let spec = parse_formula(&text, func)?;
    let model = prepare(&spec, table, references.as_ref(), family, func)?;
    let fit = fit_glmer(&model, family);
    Ok(glmer_record(&text, &model, &fit, family, conf_level))
}

// ---------------------------------------------------------------------------
// Formulas
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Name(String),
    Num(String),
    Op(char),
    Bar,
    DoubleBar,
}

#[derive(Clone, Debug)]
enum Node {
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
struct TermSet {
    intercept: bool,
    terms: Vec<Vec<String>>,
}

#[derive(Clone, Debug)]
struct RandomSpec {
    lhs: TermSet,
    group: Vec<String>,
}

#[derive(Clone, Debug)]
struct Spec {
    response: Vec<String>,
    fixed: TermSet,
    random: Vec<RandomSpec>,
}

fn tokenize(text: &str, func: &str) -> Result<Vec<Tok>> {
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

struct Parser<'a> {
    tokens: Vec<Tok>,
    at: usize,
    func: &'a str,
    text: &'a str,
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

    fn error(&self, what: &str) -> BioLangError {
        bad(format!("{}(): formula \"{}\" {what}", self.func, self.text))
    }

    fn bar(&mut self) -> Result<Node> {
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

    fn sum(&mut self) -> Result<Node> {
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

fn parse_formula(text: &str, func: &str) -> Result<Spec> {
    let Some((left, right)) = text.split_once('~') else {
        return Err(bad(format!(
            "{func}(): formula \"{text}\" needs a '~' between the outcome and the predictors, as in \"y ~ x + (1 | subject)\""
        )));
    };
    if right.contains('~') {
        return Err(bad(format!(
            "{func}(): formula \"{text}\" has more than one '~'"
        )));
    }
    let mut lhs = Parser {
        tokens: tokenize(left, func)?,
        at: 0,
        func,
        text,
    };
    let outcome = lhs.sum()?;
    if lhs.at != lhs.tokens.len() {
        return Err(lhs.error("has more than one outcome before the '~'"));
    }
    let response = match outcome {
        Node::Name(name) => vec![name],
        Node::Call(name, args) if name == "cbind" => {
            // cbind(successes, failures), or cbind(successes, trials - successes)
            // as R code often writes it: the failures as a difference.
            let wrong = || {
                bad(format!(
                    "{func}(): cbind() takes the successes and the failures, as two column names or as cbind(successes, trials - successes)"
                ))
            };
            match args.as_slice() {
                [Node::Name(s), Node::Name(f)] => vec![s.clone(), f.clone()],
                [Node::Name(s), Node::Bin('-', total, minus)] => match (total.as_ref(), minus.as_ref()) {
                    (Node::Name(t), Node::Name(m)) => vec![s.clone(), t.clone(), m.clone()],
                    _ => return Err(wrong()),
                },
                _ => return Err(wrong()),
            }
        }
        _ => {
            return Err(bad(format!(
                "{func}(): formula \"{text}\" must name one outcome column before the '~' (or cbind(successes, failures))"
            )))
        }
    };

    let mut rhs = Parser {
        tokens: tokenize(right, func)?,
        at: 0,
        func,
        text,
    };
    if rhs.tokens.is_empty() {
        return Err(rhs.error("has nothing after the '~'"));
    }
    let node = rhs.bar()?;
    if rhs.at != rhs.tokens.len() {
        return Err(rhs.error("could not be read to the end; check the parentheses"));
    }
    if matches!(node, Node::Bar(..)) {
        return Err(bad(format!(
            "{func}(): formula \"{text}\": put each random term in parentheses, as in \"y ~ x + (1 | subject)\""
        )));
    }
    let mut fixed_parts = Vec::new();
    let mut random_nodes = Vec::new();
    split_top(&node, true, &mut fixed_parts, &mut random_nodes, func)?;

    let fixed = term_set(&fixed_parts, func)?;
    let mut random = Vec::new();
    for (lhs_node, group_node, double) in random_nodes {
        let lhs = term_set(&[(true, lhs_node)], func)?;
        let groups = grouping(&group_node, func)?;
        let pieces = if double {
            let mut pieces = Vec::new();
            if lhs.intercept {
                pieces.push(TermSet {
                    intercept: true,
                    terms: Vec::new(),
                });
            }
            for term in &lhs.terms {
                pieces.push(TermSet {
                    intercept: false,
                    terms: vec![term.clone()],
                });
            }
            pieces
        } else {
            vec![lhs]
        };
        for group in groups {
            for piece in &pieces {
                if !piece.intercept && piece.terms.is_empty() {
                    return Err(bad(format!(
                        "{func}(): formula \"{text}\" has a random term with no effects; write (1 | {}) for a random intercept",
                        group.join(":")
                    )));
                }
                random.push(RandomSpec {
                    lhs: piece.clone(),
                    group: group.clone(),
                });
            }
        }
    }
    if random.is_empty() {
        return Err(bad(format!(
            "{func}(): formula \"{text}\" has no random term such as (1 | subject); without one, use {}",
            if func == "lmer" { "lm()" } else { "glm()" }
        )));
    }
    Ok(Spec {
        response,
        fixed,
        random,
    })
}

type RandomNode = (Node, Node, bool);

fn split_top(
    node: &Node,
    positive: bool,
    fixed: &mut Vec<(bool, Node)>,
    random: &mut Vec<RandomNode>,
    func: &str,
) -> Result<()> {
    match node {
        Node::Bin('+', left, right) => {
            split_top(left, positive, fixed, random, func)?;
            split_top(right, positive, fixed, random, func)
        }
        Node::Bin('-', left, right) => {
            split_top(left, positive, fixed, random, func)?;
            split_top(right, !positive, fixed, random, func)
        }
        Node::Neg(inner) => split_top(inner, !positive, fixed, random, func),
        Node::Paren(inner) => match inner.as_ref() {
            Node::Bar(left, right, double) => {
                if !positive {
                    return Err(bad(format!("{func}(): a random term cannot be subtracted")));
                }
                random.push(((**left).clone(), (**right).clone(), *double));
                Ok(())
            }
            _ => {
                fixed.push((positive, node.clone()));
                Ok(())
            }
        },
        _ => {
            fixed.push((positive, node.clone()));
            Ok(())
        }
    }
}

type Expansion = (Vec<Vec<String>>, Option<bool>);

fn same_term(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|name| b.contains(name))
}

fn union_terms(mut left: Vec<Vec<String>>, right: Vec<Vec<String>>) -> Vec<Vec<String>> {
    for term in right {
        if !left.iter().any(|t| same_term(t, &term)) {
            left.push(term);
        }
    }
    left
}

fn product_terms(left: &[Vec<String>], right: &[Vec<String>]) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for a in left {
        for b in right {
            let mut merged = a.clone();
            for name in b {
                if !merged.contains(name) {
                    merged.push(name.clone());
                }
            }
            if !out.iter().any(|t| same_term(t, &merged)) {
                out.push(merged);
            }
        }
    }
    out
}

fn expand(node: &Node, func: &str) -> Result<Expansion> {
    match node {
        Node::Name(name) => Ok((vec![vec![name.clone()]], None)),
        Node::Num(number) => match number.as_str() {
            "1" => Ok((Vec::new(), Some(true))),
            "0" => Ok((Vec::new(), Some(false))),
            other => Err(bad(format!(
                "{func}(): the number {other} in a formula means nothing; 1 adds the intercept and 0 removes it"
            ))),
        },
        Node::Paren(inner) => expand(inner, func),
        Node::Bin('+', left, right) => {
            let (a, ia) = expand(left, func)?;
            let (b, ib) = expand(right, func)?;
            Ok((union_terms(a, b), ib.or(ia)))
        }
        Node::Bin('-', left, right) => {
            let (a, ia) = expand(left, func)?;
            match right.as_ref() {
                Node::Num(n) if n == "1" => Ok((a, Some(false))),
                Node::Num(n) if n == "0" => Ok((a, Some(true))),
                other => {
                    let (b, _) = expand(other, func)?;
                    Ok((
                        a.into_iter()
                            .filter(|t| !b.iter().any(|r| same_term(t, r)))
                            .collect(),
                        ia,
                    ))
                }
            }
        }
        Node::Neg(inner) => match inner.as_ref() {
            Node::Num(n) if n == "1" => Ok((Vec::new(), Some(false))),
            Node::Num(n) if n == "0" => Ok((Vec::new(), Some(true))),
            _ => Ok((Vec::new(), None)),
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
                    ':' => product_terms(&a, &b),
                    '*' => {
                        let both = union_terms(a.clone(), b.clone());
                        union_terms(both, product_terms(&a, &b))
                    }
                    _ => {
                        let mut all = Vec::new();
                        for term in &a {
                            for name in term {
                                if !all.contains(name) {
                                    all.push(name.clone());
                                }
                            }
                        }
                        union_terms(a, product_terms(&[all], &b))
                    }
                },
                None,
            ))
        }
        Node::Bar(..) => Err(bad(format!(
            "{func}(): a random term such as (1 | g) must be added to the formula on its own, not inside another term"
        ))),
        Node::Call(name, _) => Err(bad(format!(
            "{func}(): {name}() inside a formula is not supported; add the transformed values as a column first"
        ))),
        Node::Bin(op, _, _) => Err(bad(format!(
            "{func}(): '{op}' is not a formula operator here"
        ))),
    }
}

fn names_in_order(node: &Node, out: &mut Vec<String>) {
    match node {
        Node::Name(name) => {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        Node::Num(_) => {}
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
fn term_set(parts: &[(bool, Node)], func: &str) -> Result<TermSet> {
    let mut intercept = true;
    let mut terms: Vec<Vec<String>> = Vec::new();
    let mut order = Vec::new();
    for (positive, node) in parts {
        names_in_order(node, &mut order);
        if *positive {
            let (expanded, flag) = expand(node, func)?;
            terms = union_terms(terms, expanded);
            if let Some(flag) = flag {
                intercept = flag;
            }
        } else {
            match node {
                Node::Num(n) if n == "1" => intercept = false,
                Node::Num(n) if n == "0" => intercept = true,
                other => {
                    let (removed, _) = expand(other, func)?;
                    terms.retain(|t| !removed.iter().any(|r| same_term(t, r)));
                }
            }
        }
    }
    let rank = |name: &String| order.iter().position(|n| n == name).unwrap_or(usize::MAX);
    for term in &mut terms {
        term.sort_by_key(rank);
    }
    terms.sort_by_key(|t| t.len());
    Ok(TermSet { intercept, terms })
}

/// The grouping factors of a random term: `g`, `a:b`, or `a/b`, which is
/// lme4's `b:a` and `a`.
fn grouping(node: &Node, func: &str) -> Result<Vec<Vec<String>>> {
    match node {
        Node::Name(name) => Ok(vec![vec![name.clone()]]),
        Node::Paren(inner) => grouping(inner, func),
        Node::Bin(':', left, right) => {
            let mut out = Vec::new();
            for a in grouping(left, func)? {
                for b in grouping(right, func)? {
                    let mut merged = a.clone();
                    merged.extend(b);
                    out.push(merged);
                }
            }
            Ok(out)
        }
        Node::Bin('/', left, right) => {
            let outer = grouping(left, func)?;
            let innermost = outer[0].clone();
            let mut out = Vec::new();
            for inner in grouping(right, func)? {
                let mut merged = inner;
                merged.extend(innermost.iter().cloned());
                out.push(merged);
            }
            out.extend(outer);
            Ok(out)
        }
        _ => Err(bad(format!(
            "{func}(): after the '|' of a random term name the grouping column, as in (1 | subject), (1 | site/subject) or (1 | site:subject)"
        ))),
    }
}

// ---------------------------------------------------------------------------
// The model's data
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Gaussian,
    Binomial,
    Poisson,
}

impl Family {
    fn name(self) -> &'static str {
        match self {
            Family::Gaussian => "gaussian",
            Family::Binomial => "binomial",
            Family::Poisson => "poisson",
        }
    }

    fn link(self) -> &'static str {
        match self {
            Family::Gaussian => "identity",
            Family::Binomial => "logit",
            Family::Poisson => "log",
        }
    }
}

/// One random term: its grouping factor's levels, the level of each row, and
/// the term's columns of Z for each row.
struct ReTerm {
    group: String,
    effects: Vec<String>,
    levels: Vec<String>,
    level: Vec<usize>,
    z: Vec<f64>,
    k: usize,
    start: usize,
    theta_start: usize,
}

struct Model {
    n: usize,
    p: usize,
    q: usize,
    /// Rows by fixed-effect columns.
    x: Vec<f64>,
    y: Vec<f64>,
    /// Prior weights: the number of trials for cbind(), otherwise 1.
    prior: Vec<f64>,
    fixed_names: Vec<String>,
    terms: Vec<ReTerm>,
    theta_lower: Vec<f64>,
    n0: usize,
    k0: usize,
    q1: usize,
    q2: usize,
    /// For each level of the first term, the effects of the other terms that
    /// share a row with it.
    nz: Vec<Vec<usize>>,
    rows_used: usize,
    rows_dropped: usize,
}

/// Levels as model_design orders them: by number for coded values,
/// alphabetically (ignoring case first) for text.
fn order_levels(levels: &mut [(String, String, Option<f64>)]) {
    if levels.iter().all(|(_, _, number)| number.is_some()) {
        levels.sort_by(|a, b| a.2.unwrap().total_cmp(&b.2.unwrap()));
    } else {
        levels.sort_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then(a.0.cmp(&b.0))
        });
    }
}

fn unique_levels(
    table: &Table,
    ix: usize,
    rows: &[usize],
    labelled: bool,
) -> Vec<(String, String, Option<f64>)> {
    let mut seen: Vec<(String, String, Option<f64>)> = Vec::new();
    let mut index = HashMap::new();
    for &r in rows {
        let cell = &table.rows[r][ix];
        let key = category_key(cell).expect("checked when the rows were chosen");
        if index.contains_key(&key) {
            continue;
        }
        index.insert(key.clone(), seen.len());
        let label = if labelled {
            table
                .value_label(ix, cell)
                .map(str::to_string)
                .unwrap_or_else(|| key.clone())
        } else {
            key.clone()
        };
        let number = match cell {
            Value::Str(_) | Value::Bool(_) => None,
            other => numeric_cell(other),
        };
        seen.push((key, label, number));
    }
    order_levels(&mut seen);
    seen
}

/// A predictor: its numbers, or its categories and each row's category.
struct Variable {
    name: String,
    levels: Option<Vec<String>>,
    values: Vec<f64>,
}

/// The columns of a term set, named and coded as R's model.matrix codes them:
/// a category is compared with its reference when the term without it is
/// already in the model (the intercept, for a main effect), and otherwise
/// gets one column per category.
fn design_columns(set: &TermSet, vars: &[Variable], n: usize) -> (Vec<String>, Vec<Vec<f64>>) {
    let var = |name: &str| vars.iter().find(|v| v.name == name).expect("collected");
    let mut names = Vec::new();
    let mut columns = Vec::new();
    let mut present: Vec<Vec<String>> = Vec::new();
    if set.intercept {
        names.push("(Intercept)".to_string());
        columns.push(vec![1.0; n]);
        present.push(Vec::new());
    }
    for term in &set.terms {
        let mut built: Vec<(String, Vec<f64>)> = vec![(String::new(), vec![1.0; n])];
        let mut spans_intercept = false;
        for name in term {
            let variable = var(name);
            let parts: Vec<(String, Vec<f64>)> = match &variable.levels {
                None => vec![(name.clone(), variable.values.clone())],
                Some(levels) => {
                    let rest: Vec<String> = term.iter().filter(|t| *t != name).cloned().collect();
                    let contrasts = present.iter().any(|t| same_term(t, &rest));
                    if !contrasts && term.len() == 1 {
                        spans_intercept = true;
                    }
                    let first = usize::from(contrasts);
                    (first..levels.len())
                        .map(|level| {
                            (
                                format!("{name}{}", levels[level]),
                                variable
                                    .values
                                    .iter()
                                    .map(|&v| if v as usize == level { 1.0 } else { 0.0 })
                                    .collect(),
                            )
                        })
                        .collect()
                }
            };
            let mut next = Vec::with_capacity(built.len() * parts.len());
            for (part_name, part_values) in &parts {
                for (built_name, built_values) in &built {
                    let label = if built_name.is_empty() {
                        part_name.clone()
                    } else {
                        format!("{built_name}:{part_name}")
                    };
                    let values = built_values
                        .iter()
                        .zip(part_values)
                        .map(|(a, b)| a * b)
                        .collect();
                    next.push((label, values));
                }
            }
            built = next;
        }
        for (name, values) in built {
            names.push(name);
            columns.push(values);
        }
        present.push(term.clone());
        if spans_intercept {
            present.push(Vec::new());
        }
    }
    (names, columns)
}

fn prepare(
    spec: &Spec,
    table: &Table,
    references: Option<&RecordMap>,
    family: Family,
    func: &str,
) -> Result<Model> {
    let column = |name: &str| {
        table.col_index(name).ok_or_else(|| {
            bad(format!(
                "{func}(): column '{name}' not found; the columns are {}",
                table.columns.join(", ")
            ))
        })
    };
    if spec.response.len() >= 2 && family != Family::Binomial {
        return Err(bad(format!(
            "{func}(): cbind(successes, failures) is a binomial outcome; use glmer() with family binomial"
        )));
    }
    let response_ix = spec
        .response
        .iter()
        .map(|name| column(name))
        .collect::<Result<Vec<_>>>()?;

    let mut predictors: Vec<String> = Vec::new();
    let add = |name: &String, list: &mut Vec<String>| {
        if !list.contains(name) {
            list.push(name.clone());
        }
    };
    for term in &spec.fixed.terms {
        term.iter().for_each(|n| add(n, &mut predictors));
    }
    for random in &spec.random {
        for term in &random.lhs.terms {
            term.iter().for_each(|n| add(n, &mut predictors));
        }
    }
    let mut groupers: Vec<String> = Vec::new();
    for random in &spec.random {
        random.group.iter().for_each(|n| add(n, &mut groupers));
    }
    for name in predictors.iter().chain(&groupers) {
        if spec.response.contains(name) {
            return Err(bad(format!(
                "{func}(): '{name}' is the outcome and also a predictor or grouping column"
            )));
        }
    }
    let predictor_ix = predictors
        .iter()
        .map(|name| column(name))
        .collect::<Result<Vec<_>>>()?;
    let grouper_ix = groupers
        .iter()
        .map(|name| column(name))
        .collect::<Result<Vec<_>>>()?;
    let categorical: Vec<bool> = predictor_ix
        .iter()
        .map(|&ix| {
            matches!(
                table.col_meta_at(ix).and_then(|m| m.measure),
                Some(bl_core::value::MeasureLevel::Nominal | bl_core::value::MeasureLevel::Ordinal)
            ) || table
                .rows
                .iter()
                .any(|row| matches!(row[ix], Value::Str(_)) && !table.is_missing(ix, &row[ix]))
        })
        .collect();

    // The rows with every value present.
    let mut used = Vec::new();
    let mut dropped = 0usize;
    for (r, row) in table.rows.iter().enumerate() {
        let mut complete = true;
        for (name, &ix) in spec.response.iter().zip(&response_ix) {
            let cell = &row[ix];
            if table.is_missing(ix, cell) {
                complete = false;
            } else if numeric_cell(cell).is_none() {
                return Err(bad(format!(
                    "{func}(): the outcome '{name}' holds {} at row {}; it must be numbers{}",
                    if matches!(cell, Value::Str(_)) {
                        format!("text (\"{cell}\")")
                    } else {
                        cell.type_of().to_string()
                    },
                    r + 1,
                    if family == Family::Binomial {
                        ", 0 and 1 for a yes/no outcome"
                    } else {
                        ""
                    }
                )));
            }
        }
        for ((name, &ix), &cat) in predictors.iter().zip(&predictor_ix).zip(&categorical) {
            let cell = &row[ix];
            if table.is_missing(ix, cell) {
                complete = false;
            } else if (cat && category_key(cell).is_none())
                || (!cat && numeric_cell(cell).is_none())
            {
                return Err(bad(format!(
                    "{func}(): column '{name}' holds {} at row {}, which is not a number or a category",
                    cell.type_of(),
                    r + 1
                )));
            }
        }
        for (name, &ix) in groupers.iter().zip(&grouper_ix) {
            let cell = &row[ix];
            if table.is_missing(ix, cell) {
                complete = false;
            } else if category_key(cell).is_none() {
                return Err(bad(format!(
                    "{func}(): grouping column '{name}' holds {} at row {}",
                    cell.type_of(),
                    r + 1
                )));
            }
        }
        if complete {
            used.push(r);
        } else {
            dropped += 1;
        }
    }
    let n = used.len();
    if n == 0 {
        return Err(bad(format!(
            "{func}(): no row has a value in every column of the model"
        )));
    }

    // Predictors: numbers, or categories in order, the reference first.
    let mut vars = Vec::new();
    for ((name, &ix), &cat) in predictors.iter().zip(&predictor_ix).zip(&categorical) {
        if !cat {
            vars.push(Variable {
                name: name.clone(),
                levels: None,
                values: used
                    .iter()
                    .map(|&r| numeric_cell(&table.rows[r][ix]).expect("checked"))
                    .collect(),
            });
            continue;
        }
        let mut levels = unique_levels(table, ix, &used, true);
        if let Some(choice) = references.and_then(|r| r.get(name.as_str())) {
            let wanted = category_key(choice).unwrap_or_default();
            let at =
                levels
                    .iter()
                    .position(|(key, label, _)| *key == wanted || *label == wanted)
                    .ok_or_else(|| {
                        bad(format!(
                        "{func}(): '{wanted}' is not a category of '{name}'; the categories are {}",
                        levels.iter().map(|l| l.1.as_str()).collect::<Vec<_>>().join(", ")
                    ))
                    })?;
            let reference = levels.remove(at);
            levels.insert(0, reference);
        }
        if levels.len() < 2 {
            return Err(bad(format!(
                "{func}(): '{name}' has only one category ({}) in the rows used, so there is nothing to compare it with",
                levels[0].1
            )));
        }
        let position: HashMap<&str, usize> = levels
            .iter()
            .enumerate()
            .map(|(i, (key, _, _))| (key.as_str(), i))
            .collect();
        let values = used
            .iter()
            .map(|&r| {
                let key = category_key(&table.rows[r][ix]).expect("checked");
                position[key.as_str()] as f64
            })
            .collect();
        vars.push(Variable {
            name: name.clone(),
            levels: Some(levels.into_iter().map(|(_, label, _)| label).collect()),
            values,
        });
    }
    if let Some(choices) = references {
        for (name, _) in choices.iter() {
            match vars.iter().find(|v| v.name == name.as_str()) {
                Some(Variable { levels: Some(_), .. }) => {}
                Some(_) => {
                    return Err(bad(format!(
                        "{func}(): '{name}' is numeric, so it has no reference category; set_measure(t, \"{name}\", \"nominal\") makes coded values categories"
                    )))
                }
                None => {
                    return Err(bad(format!(
                        "{func}(): reference names '{name}', which is not a predictor in the formula"
                    )))
                }
            }
        }
    }

    // Fixed effects.
    let (fixed_names, fixed_columns) = design_columns(&spec.fixed, &vars, n);
    let p = fixed_names.len();
    let mut x = vec![0.0; n * p];
    for (c, values) in fixed_columns.iter().enumerate() {
        for (i, v) in values.iter().enumerate() {
            x[i * p + c] = *v;
        }
    }

    // Grouping factors: each column's levels, then each combination present.
    let mut group_levels: HashMap<String, (HashMap<String, usize>, Vec<String>)> = HashMap::new();
    for (name, &ix) in groupers.iter().zip(&grouper_ix) {
        let levels = unique_levels(table, ix, &used, false);
        let position = levels
            .iter()
            .enumerate()
            .map(|(i, (key, _, _))| (key.clone(), i))
            .collect();
        let keys = levels.into_iter().map(|(key, _, _)| key).collect();
        group_levels.insert(name.clone(), (position, keys));
    }
    let mut terms = Vec::new();
    for random in &spec.random {
        let (effects, columns) = design_columns(&random.lhs, &vars, n);
        let k = effects.len();
        let mut combos: Vec<Vec<usize>> = Vec::with_capacity(n);
        for &r in &used {
            combos.push(
                random
                    .group
                    .iter()
                    .map(|name| {
                        let ix = table.col_index(name).expect("checked");
                        let key = category_key(&table.rows[r][ix]).expect("checked");
                        group_levels[name].0[&key]
                    })
                    .collect(),
            );
        }
        let mut distinct = combos.clone();
        distinct.sort();
        distinct.dedup();
        let index: HashMap<&Vec<usize>, usize> =
            distinct.iter().enumerate().map(|(i, c)| (c, i)).collect();
        let level = combos.iter().map(|c| index[c]).collect::<Vec<_>>();
        let levels = distinct
            .iter()
            .map(|combo| {
                combo
                    .iter()
                    .zip(&random.group)
                    .map(|(&i, name)| group_levels[name].1[i].clone())
                    .collect::<Vec<_>>()
                    .join(":")
            })
            .collect::<Vec<_>>();
        let mut z = vec![0.0; n * k];
        for (c, values) in columns.iter().enumerate() {
            for (i, v) in values.iter().enumerate() {
                z[i * k + c] = *v;
            }
        }
        terms.push(ReTerm {
            group: random.group.join(":"),
            effects,
            levels,
            level,
            z,
            k,
            start: 0,
            theta_start: 0,
        });
    }
    // lme4 puts the terms with more levels first, when they are not already.
    let counts: Vec<usize> = terms.iter().map(|t| t.levels.len()).collect();
    if counts.windows(2).any(|w| w[1] > w[0]) {
        let mut order: Vec<usize> = (0..terms.len()).collect();
        order.sort_by_key(|&i| counts[i]);
        order.reverse();
        let mut taken: Vec<Option<ReTerm>> = terms.into_iter().map(Some).collect();
        terms = order
            .iter()
            .map(|&i| taken[i].take().expect("once"))
            .collect();
    }
    let mut start = 0;
    let mut theta_start = 0;
    let mut theta_lower = Vec::new();
    for term in &mut terms {
        if term.levels.len() < 2 {
            return Err(bad(format!(
                "{func}(): grouping '{}' has only one level in the rows used, so it has no variance to estimate",
                term.group
            )));
        }
        term.start = start;
        term.theta_start = theta_start;
        start += term.levels.len() * term.k;
        for c in 0..term.k {
            for r in c..term.k {
                theta_lower.push(if r == c { 0.0 } else { f64::NEG_INFINITY });
            }
        }
        theta_start += term.k * (term.k + 1) / 2;
    }
    let q = start;
    let n0 = terms[0].levels.len();
    let k0 = terms[0].k;
    let q1 = n0 * k0;
    let q2 = q - q1;
    if q2.saturating_mul(q1) > 40_000_000 {
        return Err(bad(format!(
            "{func}(): the crossed random effects are too many for this fitter ({q2} effects crossed with {q1}); fit fewer grouping levels"
        )));
    }
    if family == Family::Gaussian {
        for term in &terms {
            if term.levels.len() >= n {
                return Err(bad(format!(
                    "{func}(): grouping '{}' has {} levels for {n} rows, so its variance cannot be told from the residual variance",
                    term.group,
                    term.levels.len()
                )));
            }
        }
        if q >= n {
            return Err(bad(format!(
                "{func}(): {q} random effects for {n} rows; the model needs more rows than random effects"
            )));
        }
    }
    let mut nz = vec![Vec::new(); n0];
    if q2 > 0 {
        for i in 0..n {
            let j = terms[0].level[i];
            for term in &terms[1..] {
                let base = term.start + term.level[i] * term.k - q1;
                nz[j].extend(base..base + term.k);
            }
        }
        for list in &mut nz {
            list.sort_unstable();
            list.dedup();
        }
    }

    // The outcome.
    let read = |r: usize, ix: usize| numeric_cell(&table.rows[r][ix]).expect("checked");
    let mut y = Vec::with_capacity(n);
    let mut prior = Vec::with_capacity(n);
    for &r in &used {
        match (family, response_ix.as_slice()) {
            (Family::Binomial, [success, rest @ ..]) if !rest.is_empty() => {
                let s = read(r, *success);
                let f = match rest {
                    [failure] => read(r, *failure),
                    [total, minus] => read(r, *total) - read(r, *minus),
                    _ => unreachable!("cbind() has two arguments"),
                };
                if s < 0.0 || f < 0.0 || s.fract() != 0.0 || f.fract() != 0.0 {
                    return Err(bad(format!(
                        "{func}(): cbind() counts must be whole numbers of at least 0; row {} has {s} and {f}",
                        r + 1
                    )));
                }
                let trials = s + f;
                y.push(if trials > 0.0 { s / trials } else { 0.0 });
                prior.push(trials);
            }
            (Family::Binomial, [ix]) => {
                let value = read(r, *ix);
                if value != 0.0 && value != 1.0 {
                    return Err(bad(format!(
                        "{func}(): a binomial outcome must be 0 or 1, or cbind(successes, failures); '{}' is {value} at row {}",
                        spec.response[0],
                        r + 1
                    )));
                }
                y.push(value);
                prior.push(1.0);
            }
            (Family::Poisson, [ix]) => {
                let value = read(r, *ix);
                if value < 0.0 || value.fract() != 0.0 {
                    return Err(bad(format!(
                        "{func}(): a Poisson outcome is a count, a whole number of at least 0; '{}' is {value} at row {}",
                        spec.response[0],
                        r + 1
                    )));
                }
                y.push(value);
                prior.push(1.0);
            }
            (_, [ix]) => {
                y.push(read(r, *ix));
                prior.push(1.0);
            }
            _ => unreachable!("one outcome, or cbind() for binomial"),
        }
    }

    let model = Model {
        n,
        p,
        q,
        x,
        y,
        prior,
        fixed_names,
        terms,
        theta_lower,
        n0,
        k0,
        q1,
        q2,
        nz,
        rows_used: n,
        rows_dropped: dropped,
    };
    // Collinear fixed effects make every fit fail; name them now.
    let mut xtx = vec![0.0; p * p];
    for i in 0..n {
        let row = &model.x[i * p..(i + 1) * p];
        for a in 0..p {
            for b in 0..=a {
                xtx[a * p + b] += row[a] * row[b];
            }
        }
    }
    if let Some(column) = dependent_column(&xtx, p) {
        return Err(bad(format!(
            "{func}(): the fixed effect '{}' is a combination of the ones before it (the columns are collinear), so it cannot be estimated; leave it out",
            model.fixed_names[column]
        )));
    }
    Ok(model)
}

/// The first column of a cross-product matrix that the earlier ones explain.
fn dependent_column(lower: &[f64], p: usize) -> Option<usize> {
    let mut l = vec![0.0; p * p];
    for j in 0..p {
        let mut s = lower[j * p + j];
        for k in 0..j {
            s -= l[j * p + k] * l[j * p + k];
        }
        if s <= 1e-9 * lower[j * p + j].max(f64::MIN_POSITIVE) {
            return Some(j);
        }
        let d = s.sqrt();
        l[j * p + j] = d;
        for i in j + 1..p {
            let mut s = lower[i * p + j];
            for k in 0..j {
                s -= l[i * p + k] * l[j * p + k];
            }
            l[i * p + j] = s / d;
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Dense helpers
// ---------------------------------------------------------------------------

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Cholesky factor in place: `a` (n × n, row major, lower triangle read)
/// becomes L with zeros above the diagonal.
fn cholesky(a: &mut [f64], n: usize) -> bool {
    for j in 0..n {
        let mut s = a[j * n + j];
        for k in 0..j {
            s -= a[j * n + k] * a[j * n + k];
        }
        if !(s > 0.0) || !s.is_finite() {
            return false;
        }
        let d = s.sqrt();
        a[j * n + j] = d;
        for i in j + 1..n {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= a[i * n + k] * a[j * n + k];
            }
            a[i * n + j] = s / d;
        }
        for i in 0..j {
            a[i * n + j] = 0.0;
        }
    }
    true
}

/// Solve L x = b in place.
fn solve_lower(l: &[f64], n: usize, b: &mut [f64]) {
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i * n + k] * b[k];
        }
        b[i] = s / l[i * n + i];
    }
}

/// Solve Lᵀ x = b in place.
fn solve_lower_t(l: &[f64], n: usize, b: &mut [f64]) {
    for i in (0..n).rev() {
        let mut s = b[i];
        for k in i + 1..n {
            s -= l[k * n + i] * b[k];
        }
        b[i] = s / l[i * n + i];
    }
}

/// (L Lᵀ)⁻¹ from L.
fn cholesky_inverse(l: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n * n];
    for c in 0..n {
        let mut e = vec![0.0; n];
        e[c] = 1.0;
        solve_lower(l, n, &mut e);
        solve_lower_t(l, n, &mut e);
        for r in 0..n {
            out[r * n + c] = e[r];
        }
    }
    out
}

/// A general inverse by Gauss–Jordan elimination with partial pivoting.
fn invert(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut m = a.to_vec();
    let mut inv = vec![0.0; n * n];
    for i in 0..n {
        inv[i * n + i] = 1.0;
    }
    for c in 0..n {
        let pivot = (c..n).max_by(|&x, &y| m[x * n + c].abs().total_cmp(&m[y * n + c].abs()))?;
        if !(m[pivot * n + c].abs() > 1e-300) || !m[pivot * n + c].is_finite() {
            return None;
        }
        if pivot != c {
            for k in 0..n {
                m.swap(c * n + k, pivot * n + k);
                inv.swap(c * n + k, pivot * n + k);
            }
        }
        let d = m[c * n + c];
        for k in 0..n {
            m[c * n + k] /= d;
            inv[c * n + k] /= d;
        }
        for r in 0..n {
            if r != c {
                let f = m[r * n + c];
                if f != 0.0 {
                    for k in 0..n {
                        m[r * n + k] -= f * m[c * n + k];
                        inv[r * n + k] -= f * inv[c * n + k];
                    }
                }
            }
        }
    }
    Some(inv)
}

// ---------------------------------------------------------------------------
// Penalised least squares
// ---------------------------------------------------------------------------

/// The Cholesky factor of Λᵀ Zᵀ W Z Λ + I, by blocks: `d` holds the first
/// term's diagonal blocks, `m` the rows of the other terms against the first
/// (q2 × q1), and `le` the factor of what remains of the other terms.
struct Factor {
    d: Vec<f64>,
    m: Vec<f64>,
    le: Vec<f64>,
    logdet2: f64,
}

/// A solution of the penalised least-squares problem.
struct Solution {
    beta: Vec<f64>,
    u: Vec<f64>,
    /// The Cholesky factor of the fixed effects' Schur complement.
    rx: Vec<f64>,
    ldl2: f64,
    ldrx2: f64,
}

impl Model {
    fn n_theta(&self) -> usize {
        self.theta_lower.len()
    }

    fn lambdas(&self, theta: &[f64]) -> Vec<Vec<f64>> {
        self.terms
            .iter()
            .map(|term| {
                let k = term.k;
                let mut lam = vec![0.0; k * k];
                let mut at = term.theta_start;
                for c in 0..k {
                    for r in c..k {
                        lam[r * k + c] = theta[at];
                        at += 1;
                    }
                }
                lam
            })
            .collect()
    }

    /// The nonzero entries of row i of ZΛ, the first term's first.
    fn row_entries(&self, i: usize, lams: &[Vec<f64>], out: &mut Vec<(usize, f64)>) {
        out.clear();
        for (term, lam) in self.terms.iter().zip(lams) {
            let k = term.k;
            let base = term.start + term.level[i] * k;
            let z = &term.z[i * k..(i + 1) * k];
            for e in 0..k {
                let mut v = 0.0;
                for r in e..k {
                    v += z[r] * lam[r * k + e];
                }
                out.push((base + e, v));
            }
        }
    }

    /// Λᵀ Zᵀ v.
    fn zt_times(&self, lams: &[Vec<f64>], values: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; self.q];
        let mut row = Vec::new();
        for (i, &s) in values.iter().enumerate() {
            if s == 0.0 {
                continue;
            }
            self.row_entries(i, lams, &mut row);
            for &(ix, v) in &row {
                out[ix] += v * s;
            }
        }
        out
    }

    /// Z Λ u.
    fn z_times(&self, lams: &[Vec<f64>], u: &[f64]) -> Vec<f64> {
        let mut row = Vec::new();
        (0..self.n)
            .map(|i| {
                self.row_entries(i, lams, &mut row);
                row.iter().map(|&(ix, v)| v * u[ix]).sum()
            })
            .collect()
    }

    fn x_times(&self, beta: &[f64]) -> Vec<f64> {
        (0..self.n)
            .map(|i| dot(&self.x[i * self.p..(i + 1) * self.p], beta))
            .collect()
    }

    fn factor(&self, lams: &[Vec<f64>], w: &[f64]) -> Option<Factor> {
        let (n0, k0, q1, q2) = (self.n0, self.k0, self.q1, self.q2);
        let kk = k0 * k0;
        let mut d = vec![0.0; n0 * kk];
        let mut m = vec![0.0; q2 * q1];
        let mut e = vec![0.0; q2 * q2];
        let mut row = Vec::new();
        for i in 0..self.n {
            let wi = w[i];
            if wi == 0.0 {
                continue;
            }
            self.row_entries(i, lams, &mut row);
            let (first, rest) = row.split_at(k0);
            let j = self.terms[0].level[i];
            let block = &mut d[j * kk..(j + 1) * kk];
            for a in 0..k0 {
                for b in 0..=a {
                    block[a * k0 + b] += wi * first[a].1 * first[b].1;
                }
            }
            for &(ia, va) in rest {
                let ra = ia - q1;
                let wv = wi * va;
                for &(ib, vb) in first {
                    m[ra * q1 + ib] += wv * vb;
                }
                for &(ib, vb) in rest {
                    let rb = ib - q1;
                    if rb <= ra {
                        e[ra * q2 + rb] += wv * vb;
                    }
                }
            }
        }
        let mut logdet = 0.0;
        for j in 0..n0 {
            let block = &mut d[j * kk..(j + 1) * kk];
            for a in 0..k0 {
                block[a * k0 + a] += 1.0;
            }
            if !cholesky(block, k0) {
                return None;
            }
            for a in 0..k0 {
                logdet += block[a * k0 + a].ln();
            }
        }
        if q2 > 0 {
            for j in 0..n0 {
                let block = &d[j * kk..(j + 1) * kk];
                for &a in &self.nz[j] {
                    let at = a * q1 + j * k0;
                    solve_lower(block, k0, &mut m[at..at + k0]);
                }
            }
            for j in 0..n0 {
                let rows = &self.nz[j];
                for (x, &a) in rows.iter().enumerate() {
                    for &b in &rows[..=x] {
                        let (ma, mb) = (a * q1 + j * k0, b * q1 + j * k0);
                        e[a * q2 + b] -= dot(&m[ma..ma + k0], &m[mb..mb + k0]);
                    }
                }
            }
            for a in 0..q2 {
                e[a * q2 + a] += 1.0;
            }
            if !cholesky(&mut e, q2) {
                return None;
            }
            for a in 0..q2 {
                logdet += e[a * q2 + a].ln();
            }
        }
        Some(Factor {
            d,
            m,
            le: e,
            logdet2: 2.0 * logdet,
        })
    }

    /// Solve L x = b in place.
    fn forward(&self, f: &Factor, b: &mut [f64]) {
        let (k0, q1, q2) = (self.k0, self.q1, self.q2);
        let kk = k0 * k0;
        for j in 0..self.n0 {
            solve_lower(&f.d[j * kk..(j + 1) * kk], k0, &mut b[j * k0..(j + 1) * k0]);
        }
        if q2 > 0 {
            let (b1, b2) = b.split_at_mut(q1);
            for j in 0..self.n0 {
                let x = &b1[j * k0..(j + 1) * k0];
                for &a in &self.nz[j] {
                    let at = a * q1 + j * k0;
                    b2[a] -= dot(&f.m[at..at + k0], x);
                }
            }
            solve_lower(&f.le, q2, b2);
        }
    }

    /// Solve Lᵀ x = b in place.
    fn backward(&self, f: &Factor, b: &mut [f64]) {
        let (k0, q1, q2) = (self.k0, self.q1, self.q2);
        let kk = k0 * k0;
        let (b1, b2) = b.split_at_mut(q1);
        if q2 > 0 {
            solve_lower_t(&f.le, q2, b2);
            for j in 0..self.n0 {
                for &a in &self.nz[j] {
                    let at = a * q1 + j * k0;
                    for c in 0..k0 {
                        b1[j * k0 + c] -= f.m[at + c] * b2[a];
                    }
                }
            }
        }
        for j in 0..self.n0 {
            solve_lower_t(
                &f.d[j * kk..(j + 1) * kk],
                k0,
                &mut b1[j * k0..(j + 1) * k0],
            );
        }
    }

    /// β and u minimising ‖W½(r − Xβ − ZΛu)‖² + ‖u‖².
    fn solve_joint(&self, lams: &[Vec<f64>], w: &[f64], r: &[f64]) -> Option<Solution> {
        let (n, p) = (self.n, self.p);
        let f = self.factor(lams, w)?;
        let mut rzx = Vec::with_capacity(p);
        let mut wx = vec![0.0; n];
        for c in 0..p {
            for i in 0..n {
                wx[i] = w[i] * self.x[i * p + c];
            }
            let mut v = self.zt_times(lams, &wx);
            self.forward(&f, &mut v);
            rzx.push(v);
        }
        let wr: Vec<f64> = (0..n).map(|i| w[i] * r[i]).collect();
        let mut cu = self.zt_times(lams, &wr);
        self.forward(&f, &mut cu);
        let mut xtx = vec![0.0; p * p];
        let mut rhs = vec![0.0; p];
        for i in 0..n {
            let row = &self.x[i * p..(i + 1) * p];
            for a in 0..p {
                rhs[a] += wr[i] * row[a];
                for b in 0..=a {
                    xtx[a * p + b] += w[i] * row[a] * row[b];
                }
            }
        }
        for a in 0..p {
            rhs[a] -= dot(&rzx[a], &cu);
            for b in 0..=a {
                xtx[a * p + b] -= dot(&rzx[a], &rzx[b]);
            }
        }
        if !cholesky(&mut xtx, p) {
            return None;
        }
        let ldrx2 = 2.0 * (0..p).map(|a| xtx[a * p + a].ln()).sum::<f64>();
        let mut beta = rhs;
        solve_lower(&xtx, p, &mut beta);
        solve_lower_t(&xtx, p, &mut beta);
        let mut u = cu;
        for (c, column) in rzx.iter().enumerate() {
            for (ui, z) in u.iter_mut().zip(column) {
                *ui -= z * beta[c];
            }
        }
        self.backward(&f, &mut u);
        Some(Solution {
            beta,
            u,
            rx: xtx,
            ldl2: f.logdet2,
            ldrx2,
        })
    }
}

// ---------------------------------------------------------------------------
// Optimisation and numerical derivatives
// ---------------------------------------------------------------------------

struct Optimum {
    x: Vec<f64>,
    f: f64,
    evaluations: usize,
    converged: bool,
}

/// Nelder–Mead, keeping every point within the lower bounds.
fn nelder_mead(
    f: &mut dyn FnMut(&[f64]) -> f64,
    start: &[f64],
    step: &[f64],
    lower: &[f64],
    max_evaluations: usize,
) -> Optimum {
    let dim = start.len();
    let clamp = |x: &mut [f64]| {
        for (v, lo) in x.iter_mut().zip(lower) {
            if *v < *lo {
                *v = *lo;
            }
        }
    };
    let mut evaluations = 0usize;
    let mut eval = |x: &[f64], evaluations: &mut usize| {
        *evaluations += 1;
        let value = f(x);
        if value.is_finite() {
            value
        } else {
            f64::INFINITY
        }
    };
    let mut simplex: Vec<(Vec<f64>, f64)> = Vec::with_capacity(dim + 1);
    let mut first = start.to_vec();
    clamp(&mut first);
    let f0 = eval(&first, &mut evaluations);
    simplex.push((first.clone(), f0));
    for i in 0..dim {
        let mut point = first.clone();
        point[i] += step[i];
        clamp(&mut point);
        if point[i] == first[i] {
            point[i] -= step[i];
        }
        let value = eval(&point, &mut evaluations);
        simplex.push((point, value));
    }
    let mut converged = false;
    loop {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let best = simplex[0].1;
        let worst = simplex[dim].1;
        let spread_f = worst - best;
        let spread_x = simplex[1..]
            .iter()
            .flat_map(|(x, _)| {
                x.iter()
                    .zip(&simplex[0].0)
                    .map(|(a, b)| (a - b).abs() / (1.0 + b.abs()))
            })
            .fold(0.0, f64::max);
        if (spread_f <= 1e-13 * (1.0 + best.abs()) && spread_x <= 1e-6) || spread_x <= 1e-10 {
            converged = best.is_finite();
            break;
        }
        if evaluations >= max_evaluations {
            break;
        }
        let mut centroid = vec![0.0; dim];
        for (x, _) in &simplex[..dim] {
            for (c, v) in centroid.iter_mut().zip(x) {
                *c += v / dim as f64;
            }
        }
        let toward = |from: &[f64], to: &[f64], t: f64| -> Vec<f64> {
            let mut point: Vec<f64> = from.iter().zip(to).map(|(a, b)| a + t * (b - a)).collect();
            clamp(&mut point);
            point
        };
        let worst_x = simplex[dim].0.clone();
        let reflected = toward(&centroid, &worst_x, -1.0);
        let fr = eval(&reflected, &mut evaluations);
        if fr < best {
            let expanded = toward(&centroid, &worst_x, -2.0);
            let fe = eval(&expanded, &mut evaluations);
            simplex[dim] = if fe < fr {
                (expanded, fe)
            } else {
                (reflected, fr)
            };
        } else if fr < simplex[dim - 1].1 {
            simplex[dim] = (reflected, fr);
        } else {
            let (contracted, fc) = if fr < worst {
                let point = toward(&centroid, &reflected, 0.5);
                let value = eval(&point, &mut evaluations);
                (point, value)
            } else {
                let point = toward(&centroid, &worst_x, 0.5);
                let value = eval(&point, &mut evaluations);
                (point, value)
            };
            if fc < fr.min(worst) {
                simplex[dim] = (contracted, fc);
            } else {
                let best_x = simplex[0].0.clone();
                for entry in simplex.iter_mut().skip(1) {
                    let point = toward(&best_x, &entry.0, 0.5);
                    let value = eval(&point, &mut evaluations);
                    *entry = (point, value);
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (x, f) = simplex.swap_remove(0);
    Optimum {
        x,
        f,
        evaluations,
        converged,
    }
}

/// Nelder–Mead restarted from its best point with a smaller simplex until a
/// restart no longer improves the minimum.
fn minimise(
    f: &mut dyn FnMut(&[f64]) -> f64,
    start: &[f64],
    step: &[f64],
    lower: &[f64],
) -> Optimum {
    let budget = 4000 * (start.len() + 1);
    let mut best = nelder_mead(f, start, step, lower, budget);
    let mut evaluations = best.evaluations;
    for round in 0..6 {
        let scale = if round == 0 { 0.05 } else { 0.01 };
        let small: Vec<f64> = step
            .iter()
            .zip(&best.x)
            .map(|(s, x)| (s * scale).max(1e-4 * x.abs()).max(1e-6))
            .collect();
        let next = nelder_mead(f, &best.x, &small, lower, budget);
        evaluations += next.evaluations;
        let improved = next.f < best.f - 1e-11 * (1.0 + best.f.abs());
        let converged = next.converged;
        if next.f <= best.f {
            best = Optimum { converged, ..next };
        }
        if !improved {
            break;
        }
    }
    best.evaluations = evaluations;
    best
}

/// Each second derivative by central differences at h, h/2, h/4 and h/8,
/// combined by Richardson extrapolation.
fn hessian(f: &mut dyn FnMut(&[f64]) -> f64, x: &[f64], h0: &[f64]) -> Vec<f64> {
    let d = x.len();
    let fx = f(x);
    let mut out = vec![0.0; d * d];
    let at = |deltas: &[(usize, f64)]| {
        let mut point = x.to_vec();
        for &(i, h) in deltas {
            point[i] += h;
        }
        point
    };
    for i in 0..d {
        for j in 0..=i {
            let mut table = [[0.0; 4]; 4];
            for s in 0..4 {
                let scale = 0.5f64.powi(s as i32);
                let (hi, hj) = (h0[i] * scale, h0[j] * scale);
                table[s][0] = if i == j {
                    (f(&at(&[(i, hi)])) - 2.0 * fx + f(&at(&[(i, -hi)]))) / (hi * hi)
                } else {
                    (f(&at(&[(i, hi), (j, hj)]))
                        - f(&at(&[(i, hi), (j, -hj)]))
                        - f(&at(&[(i, -hi), (j, hj)]))
                        + f(&at(&[(i, -hi), (j, -hj)])))
                        / (4.0 * hi * hj)
                };
                for m in 1..=s {
                    let factor = 4f64.powi(m as i32);
                    table[s][m] = (factor * table[s][m - 1] - table[s - 1][m - 1]) / (factor - 1.0);
                }
            }
            out[i * d + j] = table[3][3];
            out[j * d + i] = table[3][3];
        }
    }
    out
}

/// The Jacobian of a vector function, by Richardson-extrapolated central
/// differences: rows are the function's outputs.
fn jacobian(
    f: &mut dyn FnMut(&[f64]) -> Vec<f64>,
    x: &[f64],
    h0: &[f64],
    outputs: usize,
) -> Vec<Vec<f64>> {
    let d = x.len();
    let mut out = vec![vec![0.0; d]; outputs];
    for i in 0..d {
        let mut table = vec![[[0.0; 4]; 4]; outputs];
        for s in 0..4 {
            let h = h0[i] * 0.5f64.powi(s as i32);
            let mut up = x.to_vec();
            up[i] += h;
            let mut down = x.to_vec();
            down[i] -= h;
            let (fu, fd) = (f(&up), f(&down));
            for o in 0..outputs {
                table[o][s][0] = (fu[o] - fd[o]) / (2.0 * h);
                for m in 1..=s {
                    let factor = 4f64.powi(m as i32);
                    table[o][s][m] =
                        (factor * table[o][s][m - 1] - table[o][s - 1][m - 1]) / (factor - 1.0);
                }
            }
        }
        for o in 0..outputs {
            out[o][i] = table[o][3][3];
        }
    }
    out
}

fn derivative_steps(x: &[f64]) -> Vec<f64> {
    x.iter().map(|v| 1e-2 * v.abs() + 1e-3).collect()
}

fn initial_theta(model: &Model) -> Vec<f64> {
    model
        .theta_lower
        .iter()
        .map(|&lower| if lower == 0.0 { 1.0 } else { 0.0 })
        .collect()
}

/// lme4's isSingular(): a variance parameter within 1e-4 of its bound.
fn is_singular(model: &Model, theta: &[f64]) -> bool {
    theta
        .iter()
        .zip(&model.theta_lower)
        .any(|(t, &lower)| lower == 0.0 && *t < 1e-4)
}

// ---------------------------------------------------------------------------
// lmer
// ---------------------------------------------------------------------------

struct LmerState {
    beta: Vec<f64>,
    u: Vec<f64>,
    rx: Vec<f64>,
    ldl2: f64,
    ldrx2: f64,
    /// ‖y − Xβ − ZΛu‖² + ‖u‖².
    prss: f64,
}

impl Model {
    fn lmer_state(&self, theta: &[f64]) -> Option<LmerState> {
        let lams = self.lambdas(theta);
        let w = vec![1.0; self.n];
        let solution = self.solve_joint(&lams, &w, &self.y)?;
        let zu = self.z_times(&lams, &solution.u);
        let xb = self.x_times(&solution.beta);
        let prss = solution.u.iter().map(|u| u * u).sum::<f64>()
            + (0..self.n)
                .map(|i| (self.y[i] - xb[i] - zu[i]).powi(2))
                .sum::<f64>();
        Some(LmerState {
            beta: solution.beta,
            u: solution.u,
            rx: solution.rx,
            ldl2: solution.ldl2,
            ldrx2: solution.ldrx2,
            prss,
        })
    }

    /// The profiled REML criterion or ML deviance, as lme4's devfun gives it.
    fn lmer_criterion(&self, theta: &[f64], reml: bool) -> f64 {
        let Some(state) = self.lmer_state(theta) else {
            return f64::INFINITY;
        };
        let two_pi = 2.0 * std::f64::consts::PI;
        if reml {
            let df = (self.n - self.p) as f64;
            state.ldl2 + state.ldrx2 + df * (1.0 + (two_pi * state.prss / df).ln())
        } else {
            let n = self.n as f64;
            state.ldl2 + n * (1.0 + (two_pi * state.prss / n).ln())
        }
    }
}

struct LmerFit {
    theta: Vec<f64>,
    beta: Vec<f64>,
    b: Vec<f64>,
    sigma: f64,
    vcov: Vec<f64>,
    df: Vec<Option<f64>>,
    criterion: f64,
    fitted: Vec<f64>,
    evaluations: usize,
    converged: bool,
    warnings: Vec<String>,
}

fn fit_lmer(model: &Model, reml: bool) -> LmerFit {
    let start = initial_theta(model);
    let step = vec![0.25; start.len()];
    let mut objective = |theta: &[f64]| model.lmer_criterion(theta, reml);
    let optimum = minimise(&mut objective, &start, &step, &model.theta_lower);
    let theta = optimum.x;
    let mut warnings = Vec::new();
    let state = model
        .lmer_state(&theta)
        .expect("the optimum has a finite criterion");
    let (n, p) = (model.n, model.p);
    let scale_df = if reml { n - p } else { n } as f64;
    let sigma = (state.prss / scale_df).sqrt();
    let unscaled = cholesky_inverse(&state.rx, p);
    let vcov: Vec<f64> = unscaled.iter().map(|v| v * sigma * sigma).collect();
    let lams = model.lambdas(&theta);
    let b = lambda_times(model, &lams, &state.u);
    let zb = model.z_times(&lams, &state.u);
    let xb = model.x_times(&state.beta);
    let fitted = xb.iter().zip(&zb).map(|(a, b)| a + b).collect();

    // Satterthwaite's degrees of freedom, as lmerTest computes them.
    let nth = theta.len();
    let two_pi = 2.0 * std::f64::consts::PI;
    let mut deviance = |varpar: &[f64]| -> f64 {
        let (th, sigma) = varpar.split_at(nth);
        let s2 = sigma[0] * sigma[0];
        match model.lmer_state(th) {
            Some(s) => {
                let mut d = s.ldl2 + s.prss / s2 + n as f64 * (two_pi * s2).ln();
                if reml {
                    d += s.ldrx2 - p as f64 * (two_pi * s2).ln();
                }
                d
            }
            None => f64::NAN,
        }
    };
    let mut varpar = theta.clone();
    varpar.push(sigma);
    let steps = derivative_steps(&varpar);
    let h = hessian(&mut deviance, &varpar, &steps);
    let mut df = vec![None; p];
    match invert(&h, nth + 1) {
        Some(inverse) if inverse.iter().all(|v| v.is_finite()) => {
            let a: Vec<f64> = inverse.iter().map(|v| 2.0 * v).collect();
            let mut variances = |varpar: &[f64]| -> Vec<f64> {
                let (th, sigma) = varpar.split_at(nth);
                match model.lmer_state(th) {
                    Some(s) => {
                        let inv = cholesky_inverse(&s.rx, p);
                        (0..p).map(|j| sigma[0] * sigma[0] * inv[j * p + j]).collect()
                    }
                    None => vec![f64::NAN; p],
                }
            };
            let gradients = jacobian(&mut variances, &varpar, &steps, p);
            for j in 0..p {
                let g = &gradients[j];
                let mut quadratic = 0.0;
                for r in 0..=nth {
                    for c in 0..=nth {
                        quadratic += g[r] * a[r * (nth + 1) + c] * g[c];
                    }
                }
                let variance = vcov[j * p + j];
                let value = 2.0 * variance * variance / quadratic;
                df[j] = (value.is_finite() && value > 0.0).then_some(value);
            }
        }
        _ => warnings.push(
            "The deviance's Hessian in the variance parameters could not be inverted, so there are no Satterthwaite degrees of freedom or p-values".to_string(),
        ),
    }
    if is_singular(model, &theta) {
        warnings.push(singular_warning());
    }
    if !optimum.converged {
        warnings.push(format!(
            "The optimiser stopped after {} evaluations without converging; the estimates may not be the optimum",
            optimum.evaluations
        ));
    }
    LmerFit {
        criterion: model.lmer_criterion(&theta, reml),
        theta,
        beta: state.beta,
        b,
        sigma,
        vcov,
        df,
        fitted,
        evaluations: optimum.evaluations,
        converged: optimum.converged,
        warnings,
    }
}

fn singular_warning() -> String {
    "The fit is singular: a variance is estimated as zero, or a correlation as ±1 (lme4's isSingular()). The random effects may be more than the data support; consider simplifying them.".to_string()
}

/// b = Λu.
fn lambda_times(model: &Model, lams: &[Vec<f64>], u: &[f64]) -> Vec<f64> {
    let mut b = vec![0.0; model.q];
    for (term, lam) in model.terms.iter().zip(lams) {
        let k = term.k;
        for level in 0..term.levels.len() {
            let base = term.start + level * k;
            for r in 0..k {
                b[base + r] = (0..=r).map(|c| lam[r * k + c] * u[base + c]).sum();
            }
        }
    }
    b
}

// ---------------------------------------------------------------------------
// glmer
// ---------------------------------------------------------------------------

/// μ, dμ/dη and the variance function at η, for the canonical link.
fn link_inverse(family: Family, eta: f64) -> (f64, f64, f64) {
    match family {
        Family::Binomial => {
            let mu = (1.0 / (1.0 + (-eta).exp())).clamp(f64::EPSILON, 1.0 - f64::EPSILON);
            let v = mu * (1.0 - mu);
            (mu, v.max(f64::EPSILON), v)
        }
        Family::Poisson => {
            let mu = eta.exp().max(f64::EPSILON);
            (mu, mu, mu)
        }
        Family::Gaussian => (eta, 1.0, 1.0),
    }
}

fn y_log_y(y: f64, mu: f64) -> f64 {
    if y > 0.0 {
        y * (y / mu).ln()
    } else {
        0.0
    }
}

fn deviance_residual(family: Family, y: f64, mu: f64, weight: f64) -> f64 {
    match family {
        Family::Binomial => 2.0 * weight * (y_log_y(y, mu) + y_log_y(1.0 - y, 1.0 - mu)),
        Family::Poisson => 2.0 * weight * (y_log_y(y, mu) - (y - mu)),
        Family::Gaussian => weight * (y - mu).powi(2),
    }
}

/// −2 × the conditional log-likelihood: R's family()$aic.
fn family_aic(family: Family, y: &[f64], mu: &[f64], prior: &[f64]) -> f64 {
    let mut total = 0.0;
    for ((&y, &mu), &m) in y.iter().zip(mu).zip(prior) {
        match family {
            Family::Binomial => {
                if m <= 0.0 {
                    continue;
                }
                let trials = m.round();
                let successes = (m * y).round();
                let mut log_p = dist::ln_gamma(trials + 1.0)
                    - dist::ln_gamma(successes + 1.0)
                    - dist::ln_gamma(trials - successes + 1.0);
                if successes > 0.0 {
                    log_p += successes * mu.ln();
                }
                if trials - successes > 0.0 {
                    log_p += (trials - successes) * (1.0 - mu).ln();
                }
                total += -2.0 * log_p;
            }
            Family::Poisson => {
                let log_p = if y > 0.0 { y * mu.ln() } else { 0.0 } - mu - dist::ln_gamma(y + 1.0);
                total += -2.0 * m * log_p;
            }
            Family::Gaussian => {}
        }
    }
    total
}

struct Pirls {
    u: Vec<f64>,
    beta: Vec<f64>,
    mu: Vec<f64>,
    ldl2: f64,
    /// Σ deviance residuals + ‖u‖².
    pwrss: f64,
    rx: Option<Vec<f64>>,
}

impl Model {
    fn mu_and_objective(&self, family: Family, eta: &[f64], u: &[f64]) -> (Vec<f64>, f64) {
        let mut objective = u.iter().map(|v| v * v).sum::<f64>();
        let mu: Vec<f64> = eta.iter().map(|&e| link_inverse(family, e).0).collect();
        for i in 0..self.n {
            objective += deviance_residual(family, self.y[i], mu[i], self.prior[i]);
        }
        (mu, objective)
    }

    fn working(&self, family: Family, eta: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let mut w = Vec::with_capacity(self.n);
        let mut z = Vec::with_capacity(self.n);
        for i in 0..self.n {
            let (mu, dmu, var) = link_inverse(family, eta[i]);
            w.push(self.prior[i] * dmu * dmu / var.max(f64::MIN_POSITIVE));
            z.push(eta[i] + (self.y[i] - mu) / dmu);
        }
        (w, z)
    }

    /// Penalised IRLS for u with β held at `beta` (or for β and u together
    /// when `beta` is None), from u = `start`.
    fn pirls(
        &self,
        family: Family,
        lams: &[Vec<f64>],
        beta: Option<&[f64]>,
        start: &[f64],
        start_eta: Option<&[f64]>,
    ) -> Option<Pirls> {
        let mut u = start.to_vec();
        let mut b = beta
            .map(<[f64]>::to_vec)
            .unwrap_or_else(|| vec![0.0; self.p]);
        let eta_of = |b: &[f64], u: &[f64]| -> Vec<f64> {
            let xb = self.x_times(b);
            let zu = self.z_times(lams, u);
            xb.iter().zip(&zu).map(|(a, c)| a + c).collect()
        };
        let mut eta = match start_eta {
            Some(eta) => eta.to_vec(),
            None => eta_of(&b, &u),
        };
        let (mut mu, mut current) = self.mu_and_objective(family, &eta, &u);
        if start_eta.is_some() {
            current = f64::INFINITY;
        }
        let mut rx = None;
        for _ in 0..200 {
            let (w, z) = self.working(family, &eta);
            let (target_b, target_u) = match beta {
                Some(fixed) => {
                    let xb = self.x_times(fixed);
                    let f = self.factor(lams, &w)?;
                    let r: Vec<f64> = (0..self.n).map(|i| w[i] * (z[i] - xb[i])).collect();
                    let mut target = self.zt_times(lams, &r);
                    self.forward(&f, &mut target);
                    self.backward(&f, &mut target);
                    (fixed.to_vec(), target)
                }
                None => {
                    let solution = self.solve_joint(lams, &w, &z)?;
                    (solution.beta, solution.u)
                }
            };
            let mut step = 1.0;
            let (mut next_b, mut next_u, mut next_eta, mut next_mu, mut next_value);
            loop {
                next_b = b
                    .iter()
                    .zip(&target_b)
                    .map(|(a, t)| a + step * (t - a))
                    .collect::<Vec<_>>();
                next_u = u
                    .iter()
                    .zip(&target_u)
                    .map(|(a, t)| a + step * (t - a))
                    .collect::<Vec<_>>();
                next_eta = eta_of(&next_b, &next_u);
                let (m, value) = self.mu_and_objective(family, &next_eta, &next_u);
                next_mu = m;
                next_value = value;
                // Near the mode the objective is flat to rounding, so only a
                // clear increase calls for a shorter step; a Newton step that
                // is "worse" by an ulp still moves u closer to the mode, and
                // stopping there would leave u off by ~1e-8, which the
                // log-determinant in the Laplace deviance carries straight
                // through.
                let slack = 1e-10 * (1.0 + current.abs());
                if !current.is_finite() || next_value <= current + slack || step < 1e-10 {
                    break;
                }
                step *= 0.5;
            }
            let change = next_u
                .iter()
                .zip(&u)
                .chain(next_b.iter().zip(&b))
                .map(|(a, c)| (a - c).abs())
                .fold(0.0, f64::max);
            let scale = 1.0 + u.iter().chain(&b).map(|v| v.abs()).fold(0.0, f64::max);
            let worse = current.is_finite() && next_value > current + 1e-10 * (1.0 + current.abs());
            if !worse {
                u = next_u;
                b = next_b;
                eta = next_eta;
                mu = next_mu;
                current = next_value;
            }
            if worse || change <= 1e-14 * scale {
                break;
            }
        }
        let (w, _) = self.working(family, &eta);
        let f = self.factor(lams, &w)?;
        if beta.is_none() {
            // The fixed effects' factor at the final weights, for starting
            // values of the β search.
            let solution = self.solve_joint(lams, &w, &eta)?;
            rx = Some(solution.rx);
        }
        Some(Pirls {
            u,
            beta: b,
            mu,
            ldl2: f.logdet2,
            pwrss: current,
            rx,
        })
    }

    /// lme4's Laplace deviance: −2 log L ≈ aic + ‖u‖² + log|L|².
    fn laplace(&self, family: Family, state: &Pirls) -> f64 {
        let u2: f64 = state.u.iter().map(|v| v * v).sum();
        family_aic(family, &self.y, &state.mu, &self.prior) + u2 + state.ldl2
    }
}

struct GlmerFit {
    theta: Vec<f64>,
    beta: Vec<f64>,
    b: Vec<f64>,
    vcov: Vec<f64>,
    laplace: f64,
    conditional_deviance: f64,
    fitted: Vec<f64>,
    evaluations: usize,
    converged: bool,
    warnings: Vec<String>,
}

fn fit_glmer(model: &Model, family: Family) -> GlmerFit {
    let (n, p, nth) = (model.n, model.p, model.n_theta());
    let mut warnings = Vec::new();
    // Starting values as glm() would: μ between the observations and ½.
    let start_eta: Vec<f64> = (0..n)
        .map(|i| match family {
            Family::Binomial => {
                let m = model.prior[i];
                let mu = (m * model.y[i] + 0.5) / (m + 1.0);
                (mu / (1.0 - mu)).ln()
            }
            _ => (model.y[i] + 0.1).ln(),
        })
        .collect();
    let zero_u = vec![0.0; model.q];

    // Stage 1: θ alone, with β and u from penalised IRLS together.
    let mut stage1 = |theta: &[f64]| -> f64 {
        let lams = model.lambdas(theta);
        match model.pirls(family, &lams, None, &zero_u, Some(&start_eta)) {
            Some(state) => model.laplace(family, &state),
            None => f64::INFINITY,
        }
    };
    let theta0 = initial_theta(model);
    let first = minimise(&mut stage1, &theta0, &vec![0.25; nth], &model.theta_lower);
    let lams = model.lambdas(&first.x);
    let joint = model
        .pirls(family, &lams, None, &zero_u, Some(&start_eta))
        .expect("stage one's optimum has a finite deviance");
    let u_start = joint.u.clone();
    let se: Vec<f64> = match &joint.rx {
        Some(rx) => {
            let inv = cholesky_inverse(rx, p);
            (0..p).map(|j| inv[j * p + j].sqrt()).collect()
        }
        None => vec![0.1; p],
    };

    // Stage 2: θ and β together, with u from penalised IRLS.
    let mut stage2 = |params: &[f64]| -> f64 {
        let (theta, beta) = params.split_at(nth);
        let lams = model.lambdas(theta);
        match model.pirls(family, &lams, Some(beta), &u_start, None) {
            Some(state) => model.laplace(family, &state),
            None => f64::INFINITY,
        }
    };
    let mut start = first.x.clone();
    start.extend(&joint.beta);
    let mut step: Vec<f64> = first.x.iter().map(|t| 0.1 * t.abs().max(0.25)).collect();
    step.extend(se.iter().map(|s| 0.5 * s.max(1e-4)));
    let mut lower = model.theta_lower.clone();
    lower.extend(std::iter::repeat(f64::NEG_INFINITY).take(p));
    let optimum = minimise(&mut stage2, &start, &step, &lower);
    let (theta, beta) = optimum.x.split_at(nth);
    let lams = model.lambdas(theta);
    let state = model
        .pirls(family, &lams, Some(beta), &u_start, None)
        .expect("the optimum has a finite deviance");
    let laplace = model.laplace(family, &state);
    // lme4's deviance() for a GLMM: the deviance residuals' sum of squares,
    // without the penalty on u.
    let conditional_deviance = state.pwrss - state.u.iter().map(|v| v * v).sum::<f64>();

    // Standard errors from the Hessian of the Laplace deviance, as lme4's
    // vcov() gives them.
    // Steps of a third of a standard error: large enough that rounding in
    // the deviance does not swamp the differences, and Richardson
    // extrapolation removes the truncation error such steps leave.
    let mut h0: Vec<f64> = theta.iter().map(|t| 3e-2 * t.abs() + 3e-3).collect();
    h0.extend(se.iter().map(|s| 0.3 * s.max(1e-4)));
    let h = hessian(&mut stage2, &optimum.x, &h0);
    let vcov = match invert(&h, nth + p) {
        Some(inverse) if (0..p).all(|j| inverse[(nth + j) * (nth + p) + nth + j] > 0.0) => {
            let mut v = vec![0.0; p * p];
            for a in 0..p {
                for c in 0..p {
                    v[a * p + c] = 2.0 * inverse[(nth + a) * (nth + p) + nth + c];
                }
            }
            v
        }
        _ => {
            warnings.push(
                "The Laplace deviance's Hessian is not positive definite, so the standard errors are from the penalised least-squares fit at the estimates instead".to_string(),
            );
            let (w, z) = model.working(family, &model_eta(model, &lams, beta, &state.u));
            match model.solve_joint(&lams, &w, &z) {
                Some(solution) => cholesky_inverse(&solution.rx, p),
                None => vec![f64::NAN; p * p],
            }
        }
    };
    if is_singular(model, theta) {
        warnings.push(singular_warning());
    }
    if !optimum.converged {
        warnings.push(format!(
            "The optimiser stopped after {} evaluations without converging; the estimates may not be the optimum",
            optimum.evaluations
        ));
    }
    GlmerFit {
        theta: theta.to_vec(),
        beta: beta.to_vec(),
        b: lambda_times(model, &lams, &state.u),
        vcov,
        laplace,
        conditional_deviance,
        fitted: state.mu,
        evaluations: first.evaluations + optimum.evaluations,
        converged: first.converged && optimum.converged,
        warnings,
    }
}

fn model_eta(model: &Model, lams: &[Vec<f64>], beta: &[f64], u: &[f64]) -> Vec<f64> {
    let xb = model.x_times(beta);
    let zu = model.z_times(lams, u);
    xb.iter().zip(&zu).map(|(a, b)| a + b).collect()
}

// ---------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------

fn floats(values: impl IntoIterator<Item = f64>) -> Value {
    Value::List(
        values
            .into_iter()
            .map(Value::Float)
            .collect::<Vec<_>>()
            .into(),
    )
}

fn strings(values: impl IntoIterator<Item = String>) -> Value {
    Value::List(
        values
            .into_iter()
            .map(|s| Value::Str(s.into()))
            .collect::<Vec<_>>()
            .into(),
    )
}

fn record(fields: Vec<(&str, Value)>) -> Value {
    let mut map = RecordMap::new();
    for (key, value) in fields {
        map.insert(key.into(), value);
    }
    Value::Record(map.into())
}

/// The variance of each random effect, and the correlations within a term.
fn variance_tables(
    model: &Model,
    theta: &[f64],
    scale: f64,
    residual: Option<f64>,
) -> (Value, Value) {
    let lams = model.lambdas(theta);
    let mut rows = Vec::new();
    let mut correlations = Vec::new();
    for (term, lam) in model.terms.iter().zip(&lams) {
        let k = term.k;
        let mut cov = vec![0.0; k * k];
        for a in 0..k {
            for b in 0..k {
                cov[a * k + b] =
                    scale * (0..k).map(|c| lam[a * k + c] * lam[b * k + c]).sum::<f64>();
            }
        }
        for a in 0..k {
            rows.push(vec![
                Value::Str(term.group.clone().into()),
                Value::Str(term.effects[a].clone().into()),
                Value::Float(cov[a * k + a]),
                Value::Float(cov[a * k + a].sqrt()),
            ]);
        }
        for a in 0..k {
            for b in a + 1..k {
                let denominator = (cov[a * k + a] * cov[b * k + b]).sqrt();
                correlations.push(vec![
                    Value::Str(term.group.clone().into()),
                    Value::Str(term.effects[a].clone().into()),
                    Value::Str(term.effects[b].clone().into()),
                    Value::Float(cov[a * k + b]),
                    if denominator > 0.0 {
                        Value::Float(cov[a * k + b] / denominator)
                    } else {
                        Value::Nil
                    },
                ]);
            }
        }
    }
    if let Some(sigma) = residual {
        rows.push(vec![
            Value::Str("Residual".into()),
            Value::Str("".into()),
            Value::Float(sigma * sigma),
            Value::Float(sigma),
        ]);
    }
    (
        Value::Table(Table::new(
            vec![
                "group".into(),
                "effect".into(),
                "variance".into(),
                "sd".into(),
            ],
            rows,
        )),
        Value::Table(Table::new(
            vec![
                "group".into(),
                "effect1".into(),
                "effect2".into(),
                "covariance".into(),
                "correlation".into(),
            ],
            correlations,
        )),
    )
}

/// The conditional modes, one table per grouping factor: a row per level and
/// a column per effect, as lme4's ranef() gives them.
fn random_effect_tables(model: &Model, b: &[f64]) -> (Value, Value) {
    let mut groups: Vec<&str> = Vec::new();
    for term in &model.terms {
        if !groups.contains(&term.group.as_str()) {
            groups.push(&term.group);
        }
    }
    let mut tables = RecordMap::new();
    let mut counts = RecordMap::new();
    for group in groups {
        let members: Vec<&ReTerm> = model.terms.iter().filter(|t| t.group == group).collect();
        let levels = &members[0].levels;
        let mut columns = vec!["level".to_string()];
        for term in &members {
            columns.extend(term.effects.iter().cloned());
        }
        let rows = (0..levels.len())
            .map(|level| {
                let mut row = vec![Value::Str(levels[level].clone().into())];
                for term in &members {
                    let base = term.start + level * term.k;
                    row.extend((0..term.k).map(|e| Value::Float(b[base + e])));
                }
                row
            })
            .collect();
        tables.insert(group.into(), Value::Table(Table::new(columns, rows)));
        counts.insert(group.into(), Value::Int(levels.len() as i64));
    }
    (Value::Record(tables.into()), Value::Record(counts.into()))
}

fn lmer_record(formula: &str, model: &Model, fit: &LmerFit, reml: bool, conf_level: f64) -> Value {
    let p = model.p;
    let se: Vec<f64> = (0..p).map(|j| fit.vcov[j * p + j].sqrt()).collect();
    let t: Vec<f64> = fit.beta.iter().zip(&se).map(|(b, s)| b / s).collect();
    let tail = 0.5 * (1.0 + conf_level);
    let mut p_values = Vec::new();
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for j in 0..p {
        match fit.df[j] {
            Some(df) => {
                p_values.push(Value::Float(2.0 * dist::students_t_sf(t[j].abs(), df)));
                let q = dist::students_t_quantile(tail, df);
                lower.push(Value::Float(fit.beta[j] - q * se[j]));
                upper.push(Value::Float(fit.beta[j] + q * se[j]));
            }
            None => {
                p_values.push(Value::Nil);
                lower.push(Value::Nil);
                upper.push(Value::Nil);
            }
        }
    }
    let n = model.n as f64;
    let df_model = (p + model.n_theta() + 1) as f64;
    let (variances, correlations) =
        variance_tables(model, &fit.theta, fit.sigma * fit.sigma, Some(fit.sigma));
    let (random_effects, n_groups) = random_effect_tables(model, &fit.b);
    let residuals = model.y.iter().zip(&fit.fitted).map(|(y, f)| y - f);
    let mut fields = vec![
        ("formula", Value::Str(formula.into())),
        (
            "method",
            Value::Str(if reml { "REML" } else { "ML" }.into()),
        ),
        ("terms", strings(model.fixed_names.iter().cloned())),
        ("coefficients", floats(fit.beta.iter().copied())),
        ("standard_errors", floats(se.iter().copied())),
        (
            "df",
            Value::List(
                fit.df
                    .iter()
                    .map(|d| d.map_or(Value::Nil, Value::Float))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        ("statistics", floats(t.iter().copied())),
        ("p_values", Value::List(p_values.into())),
        ("conf_lower", Value::List(lower.into())),
        ("conf_upper", Value::List(upper.into())),
        ("conf_level", Value::Float(conf_level)),
        ("variance_components", variances),
        ("correlations", correlations),
        ("random_effects", random_effects),
        ("sigma", Value::Float(fit.sigma)),
        ("theta", floats(fit.theta.iter().copied())),
        ("log_likelihood", Value::Float(-fit.criterion / 2.0)),
        ("aic", Value::Float(fit.criterion + 2.0 * df_model)),
        ("bic", Value::Float(fit.criterion + n.ln() * df_model)),
    ];
    fields.push((
        if reml { "reml_criterion" } else { "deviance" },
        Value::Float(fit.criterion),
    ));
    fields.extend([
        ("df_model", Value::Int(df_model as i64)),
        ("n_obs", Value::Int(model.n as i64)),
        ("n_groups", n_groups),
        ("singular", Value::Bool(is_singular(model, &fit.theta))),
        ("fitted", floats(fit.fitted.iter().copied())),
        ("residuals", floats(residuals)),
        ("converged", Value::Bool(fit.converged)),
        ("evaluations", Value::Int(fit.evaluations as i64)),
        ("warnings", strings(fit.warnings.iter().cloned())),
    ]);
    let [used, dropped] = row_counts(model.rows_used, model.rows_dropped);
    fields.push(used);
    fields.push(dropped);
    record(fields)
}

fn glmer_record(
    formula: &str,
    model: &Model,
    fit: &GlmerFit,
    family: Family,
    conf_level: f64,
) -> Value {
    let p = model.p;
    let se: Vec<f64> = (0..p).map(|j| fit.vcov[j * p + j].sqrt()).collect();
    let z: Vec<f64> = fit.beta.iter().zip(&se).map(|(b, s)| b / s).collect();
    let q = dist::normal_quantile(0.5 * (1.0 + conf_level));
    let n = model.n as f64;
    let df_model = (p + model.n_theta()) as f64;
    let (variances, correlations) = variance_tables(model, &fit.theta, 1.0, None);
    let (random_effects, n_groups) = random_effect_tables(model, &fit.b);
    let mut fields = vec![
        ("formula", Value::Str(formula.into())),
        ("family", Value::Str(family.name().into())),
        ("link", Value::Str(family.link().into())),
        ("method", Value::Str("Laplace".into())),
        ("terms", strings(model.fixed_names.iter().cloned())),
        ("coefficients", floats(fit.beta.iter().copied())),
        ("standard_errors", floats(se.iter().copied())),
        ("statistics", floats(z.iter().copied())),
        (
            "p_values",
            floats(z.iter().map(|z| 2.0 * dist::normal_sf(z.abs()))),
        ),
        (
            "conf_lower",
            floats((0..p).map(|j| fit.beta[j] - q * se[j])),
        ),
        (
            "conf_upper",
            floats((0..p).map(|j| fit.beta[j] + q * se[j])),
        ),
        ("conf_level", Value::Float(conf_level)),
    ];
    let ratio = match family {
        Family::Binomial => "odds_ratios",
        _ => "rate_ratios",
    };
    fields.push((ratio, floats(fit.beta.iter().map(|b| b.exp()))));
    fields.extend([
        ("variance_components", variances),
        ("correlations", correlations),
        ("random_effects", random_effects),
        ("theta", floats(fit.theta.iter().copied())),
        ("log_likelihood", Value::Float(-fit.laplace / 2.0)),
        ("aic", Value::Float(fit.laplace + 2.0 * df_model)),
        ("bic", Value::Float(fit.laplace + n.ln() * df_model)),
        ("deviance", Value::Float(fit.conditional_deviance)),
        ("df_model", Value::Int(df_model as i64)),
        ("n_obs", Value::Int(model.n as i64)),
        ("n_groups", n_groups),
        ("singular", Value::Bool(is_singular(model, &fit.theta))),
        ("fitted", floats(fit.fitted.iter().copied())),
        ("converged", Value::Bool(fit.converged)),
        ("evaluations", Value::Int(fit.evaluations as i64)),
        ("warnings", strings(fit.warnings.iter().cloned())),
    ]);
    let [used, dropped] = row_counts(model.rows_used, model.rows_dropped);
    fields.push(used);
    fields.push(dropped);
    record(fields)
}
