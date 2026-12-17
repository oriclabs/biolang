//! Static name and arity checks, run before a script does.
//!
//! `bl check` used to stop at parsing, so a misspelled variable or builtin
//! surfaced only when execution reached it, which in a long pipeline can be
//! an hour in. This pass finds names that nothing defines and calls with the
//! wrong number of arguments.
//!
//! It is deliberately conservative: a report is meant to be a real mistake.
//! Within a function body every binding counts as visible everywhere in that
//! body (and the top level of a script likewise), so the order of definitions
//! is never held against a script. Where names can arrive that the source does
//! not show (an `import` whose exports cannot be read, `with` over a computed
//! record) no name in that region is called undefined.

use std::collections::{HashMap, HashSet};

use bl_core::ast::*;
use bl_core::span::{Span, Spanned};
use bl_core::value::Arity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// What a finding is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A name nothing defines.
    Name,
    /// The arguments of a call.
    Arguments,
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub kind: Kind,
    pub severity: Severity,
    pub message: String,
    pub span: Span,
}

/// Every builtin name in the full command-line build, so that a build with
/// fewer (the browser's) can say a name needs `bl` rather than that it does
/// not exist. A test keeps it equal to the native registrations.
pub const ALL_BUILTINS: &str = include_str!("all_builtins.txt");

/// Builtins that check their own arguments instead of using their registered
/// arity, because they take functions. Kept in step with `eval_call`.
const CHECK_THEIR_OWN_ARGUMENTS: &[&str] = &[
    "map",
    "filter",
    "reduce",
    "sort",
    "mutate",
    "summarize",
    "flat_map",
    "scan",
    "mat_map",
    "any",
    "all",
    "none",
    "find",
    "find_index",
    "try_call",
    "take_while",
    "ode_solve",
    "nls",
    "par_map",
    "par_filter",
    "prop_test",
    "await_all",
    "stream_batch",
    "scatter_by",
    "bench",
    "each",
    "tap",
    "inspect",
    "group_apply",
    "partition",
    "sort_by",
    "case_when",
    "count_if",
];

/// Check a program. `imports` gives the names an `import "path"` without
/// `as` brings in, or None when they cannot be known without running it.
pub fn check_names(
    program: &Program,
    imports: &dyn Fn(&str) -> Option<Vec<String>>,
) -> Vec<Finding> {
    let builtins: HashMap<&'static str, Arity> = crate::builtins::builtin_registrations()
        .into_iter()
        .collect();
    let mut checker = Checker {
        builtins,
        imports,
        scopes: Vec::new(),
        binding_counts: HashMap::new(),
        functions: HashMap::new(),
        record_value_fields: HashMap::new(),
        findings: Vec::new(),
    };
    checker.count_bindings_in_stmts(&program.stmts);
    for stmt in &program.stmts {
        if let Stmt::Fn { name, params, .. } = &stmt.node {
            checker.functions.insert(name.clone(), params.clone());
        }
    }
    let mut top = Scope::default();
    checker.collect_stmts(&program.stmts, &mut top);
    checker.scopes.push(top);
    checker.stmts(&program.stmts);
    checker.findings.sort_by_key(|f| f.span.start);
    checker.findings
}

/// The names a module exports: everything its top level binds. None when
/// that cannot be known without running it.
pub fn module_exports(
    program: &Program,
    imports: &dyn Fn(&str) -> Option<Vec<String>>,
) -> Option<Vec<String>> {
    let checker = Checker {
        builtins: HashMap::new(),
        imports,
        scopes: Vec::new(),
        binding_counts: HashMap::new(),
        functions: HashMap::new(),
        record_value_fields: HashMap::new(),
        findings: Vec::new(),
    };
    let mut scope = Scope::default();
    checker.collect_stmts(&program.stmts, &mut scope);
    if scope.open {
        return None;
    }
    let mut names: Vec<String> = scope.names.into_iter().collect();
    names.sort();
    Some(names)
}

/// Finds what an `import` brings in by reading modules and plugin
/// manifests from disk, the way the interpreter resolves them, without
/// running anything.
#[cfg(feature = "native")]
pub struct ImportResolver {
    interpreter: std::cell::RefCell<crate::interpreter::Interpreter>,
    cache: std::cell::RefCell<HashMap<std::path::PathBuf, Option<Vec<String>>>>,
    loading: std::cell::RefCell<HashSet<std::path::PathBuf>>,
}

#[cfg(feature = "native")]
impl Default for ImportResolver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "native")]
impl ImportResolver {
    pub fn new() -> Self {
        Self {
            interpreter: std::cell::RefCell::new(crate::interpreter::Interpreter::new()),
            cache: Default::default(),
            loading: Default::default(),
        }
    }

    /// The names `import "path"` brings into a file at `from`.
    pub fn exports(
        &self,
        import_path: &str,
        from: Option<&std::path::Path>,
    ) -> Option<Vec<String>> {
        let resolved = {
            let mut interpreter = self.interpreter.borrow_mut();
            interpreter.set_current_file(from.map(std::path::Path::to_path_buf));
            interpreter.resolve_import(import_path)
        };
        let Some(resolved) = resolved else {
            return crate::plugins::resolve_plugin(import_path)
                .map(|(_, manifest)| manifest.operations);
        };
        if let Some(cached) = self.cache.borrow().get(&resolved) {
            return cached.clone();
        }
        // A cycle fails at run time; here it only means "unknown".
        if !self.loading.borrow_mut().insert(resolved.clone()) {
            return None;
        }
        let exports = std::fs::read_to_string(&resolved).ok().and_then(|source| {
            let tokens = bl_lexer::Lexer::new(&source).tokenize().ok()?;
            let parsed = bl_parser::Parser::new(tokens).parse().ok()?;
            if parsed.has_errors() {
                return None;
            }
            let nested = |path: &str| self.exports(path, Some(&resolved));
            module_exports(&parsed.program, &nested)
        });
        self.loading.borrow_mut().remove(&resolved);
        self.cache.borrow_mut().insert(resolved, exports.clone());
        exports
    }
}

#[derive(Default)]
struct Scope {
    names: HashSet<String>,
    /// Names may arrive that the source does not show.
    open: bool,
}

struct Checker<'a> {
    builtins: HashMap<&'static str, Arity>,
    imports: &'a dyn Fn(&str) -> Option<Vec<String>>,
    scopes: Vec<Scope>,
    /// How many places bind each name anywhere in the program. A call is
    /// arity-checked against a function only when nothing else could have
    /// replaced it.
    binding_counts: HashMap<String, usize>,
    /// Top-level `fn` definitions.
    functions: HashMap<String, Vec<Param>>,
    /// For a name bound by `let name = {...}`, the record's fields that hold
    /// a value rather than a function.
    record_value_fields: HashMap<String, HashSet<String>>,
    findings: Vec<Finding>,
}

fn destructured(pattern: &DestructPattern) -> Vec<String> {
    match pattern {
        DestructPattern::List(names) | DestructPattern::Record(names) => names.clone(),
        DestructPattern::ListWithRest {
            elements,
            rest_name,
        } => {
            let mut all = elements.clone();
            all.push(rest_name.clone());
            all
        }
        DestructPattern::RecordWithRest { fields, rest_name } => {
            let mut all = fields.clone();
            all.push(rest_name.clone());
            all
        }
    }
}

fn for_names(pattern: &ForPattern) -> Vec<String> {
    match pattern {
        ForPattern::Single(name) => vec![name.clone()],
        ForPattern::ListDestr(names)
        | ForPattern::RecordDestr(names)
        | ForPattern::TupleDestr(names) => names.clone(),
    }
}

fn pattern_names(pattern: &Pattern, out: &mut Vec<String>) {
    match pattern {
        Pattern::Ident(name) => out.push(name.clone()),
        Pattern::EnumVariant { bindings, .. } => out.extend(bindings.iter().cloned()),
        Pattern::TypePattern {
            binding: Some(name),
            ..
        } => out.push(name.clone()),
        Pattern::Or(alternatives) => {
            for alternative in alternatives {
                pattern_names(&alternative.node, out);
            }
        }
        _ => {}
    }
}

fn arity_text(arity: &Arity) -> String {
    let plural = |n: usize| if n == 1 { "argument" } else { "arguments" };
    match arity {
        Arity::Exact(n) => format!("{n} {}", plural(*n)),
        Arity::AtLeast(n) => format!("at least {n} {}", plural(*n)),
        Arity::Range(min, max) => format!("{min} to {max} arguments"),
    }
}

fn given_text(count: usize) -> String {
    if count == 1 {
        "1 is given".to_string()
    } else {
        format!("{count} are given")
    }
}

impl Checker<'_> {
    // ── Binding counts (whole program) ───────────────────────────────────

    fn count(&mut self, name: &str) {
        *self.binding_counts.entry(name.to_string()).or_default() += 1;
    }

    fn count_params(&mut self, params: &[Param]) {
        for param in params {
            self.count(&param.name);
        }
    }

    fn count_bindings_in_stmts(&mut self, stmts: &[Spanned<Stmt>]) {
        for stmt in stmts {
            self.count_bindings_in_stmt(&stmt.node);
        }
    }

    fn count_bindings_in_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { name, value, .. }
            | Stmt::Const { name, value, .. }
            | Stmt::Assign { name, value }
            | Stmt::NilAssign { name, value } => {
                self.count(name);
                if let Expr::Record(entries) = &value.node {
                    let fields = entries
                        .iter()
                        .filter_map(|entry| match entry {
                            RecordEntry::Field(field, value)
                                if !matches!(value.node, Expr::Lambda { .. }) =>
                            {
                                Some(field.clone())
                            }
                            _ => None,
                        })
                        .collect();
                    self.record_value_fields.insert(name.clone(), fields);
                }
                self.count_bindings_in_expr(value);
            }
            Stmt::Fn {
                name, params, body, ..
            } => {
                self.count(name);
                self.count_params(params);
                self.count_bindings_in_stmts(body);
            }
            Stmt::Pipeline { name, params, body } => {
                self.count(name);
                self.count_params(params);
                self.count_bindings_in_stmts(body);
            }
            Stmt::DestructLet { pattern, value } => {
                for name in destructured(pattern) {
                    self.count(&name);
                }
                self.count_bindings_in_expr(value);
            }
            Stmt::For {
                pattern,
                iter,
                body,
                else_body,
                ..
            } => {
                for name in for_names(pattern) {
                    self.count(&name);
                }
                self.count_bindings_in_expr(iter);
                self.count_bindings_in_stmts(body);
                if let Some(else_body) = else_body {
                    self.count_bindings_in_stmts(else_body);
                }
            }
            Stmt::ParallelFor {
                pattern,
                iter,
                body,
            } => {
                for name in for_names(pattern) {
                    self.count(&name);
                }
                self.count_bindings_in_expr(iter);
                self.count_bindings_in_stmts(body);
            }
            Stmt::Import {
                alias: Some(alias), ..
            } => self.count(alias),
            Stmt::FromImport { names, .. } => {
                for name in names {
                    self.count(name);
                }
            }
            Stmt::Impl { methods, .. } => self.count_bindings_in_stmts(methods),
            Stmt::Enum { name, variants } => {
                self.count(name);
                for variant in variants {
                    self.count(&variant.name);
                }
            }
            Stmt::Struct { name, .. } | Stmt::Trait { name, .. } | Stmt::TypeAlias { name, .. } => {
                self.count(name)
            }
            Stmt::While { condition, body } | Stmt::Unless { condition, body } => {
                self.count_bindings_in_expr(condition);
                self.count_bindings_in_stmts(body);
            }
            Stmt::Guard {
                condition,
                else_body,
            } => {
                self.count_bindings_in_expr(condition);
                self.count_bindings_in_stmts(else_body);
            }
            Stmt::With { expr, body } => {
                self.count_bindings_in_expr(expr);
                self.count_bindings_in_stmts(body);
            }
            Stmt::Expr(expr) | Stmt::Yield(expr) | Stmt::Defer(expr) | Stmt::Return(Some(expr)) => {
                self.count_bindings_in_expr(expr)
            }
            // A stage's name holds its result for the stages after it.
            Stmt::Stage { name, expr } => {
                self.count(name);
                self.count_bindings_in_expr(expr);
            }
            Stmt::IndexAssign { index, value, .. } => {
                self.count_bindings_in_expr(index);
                self.count_bindings_in_expr(value);
            }
            _ => {}
        }
    }

    fn count_bindings_in_expr(&mut self, expr: &Spanned<Expr>) {
        match &expr.node {
            Expr::PipeInto { value, name } => {
                self.count(name);
                self.count_bindings_in_expr(value);
            }
            Expr::Lambda { params, body } => {
                self.count_params(params);
                self.count_bindings_in_expr(body);
            }
            Expr::DoBlock { params, body } => {
                self.count_params(params);
                self.count_bindings_in_stmts(body);
            }
            Expr::Block(stmts) => self.count_bindings_in_stmts(stmts),
            Expr::If {
                condition,
                then_body,
                else_body,
            } => {
                self.count_bindings_in_expr(condition);
                self.count_bindings_in_stmts(then_body);
                if let Some(else_body) = else_body {
                    self.count_bindings_in_stmts(else_body);
                }
            }
            Expr::TryCatch {
                body, catch_body, ..
            } => {
                self.count_bindings_in_stmts(body);
                self.count_bindings_in_stmts(catch_body);
            }
            Expr::Pipe { left, right } | Expr::TapPipe { left, right } => {
                self.count_bindings_in_expr(left);
                self.count_bindings_in_expr(right);
            }
            Expr::Call { callee, args } => {
                self.count_bindings_in_expr(callee);
                for arg in args {
                    self.count_bindings_in_expr(&arg.value);
                }
            }
            _ => {}
        }
    }

    // ── Collection: the names a body binds ───────────────────────────────

    fn collect_stmts(&self, stmts: &[Spanned<Stmt>], scope: &mut Scope) {
        for stmt in stmts {
            self.collect_stmt(&stmt.node, scope);
        }
    }

    fn collect_stmt(&self, stmt: &Stmt, scope: &mut Scope) {
        let add = |name: &str, scope: &mut Scope| {
            scope.names.insert(name.to_string());
        };
        match stmt {
            Stmt::Let { name, value, .. }
            | Stmt::Const { name, value, .. }
            | Stmt::NilAssign { name, value } => {
                add(name, scope);
                self.collect_expr(value, scope);
            }
            Stmt::Assign { value, .. } => self.collect_expr(value, scope),
            Stmt::IndexAssign { index, value, .. } => {
                self.collect_expr(index, scope);
                self.collect_expr(value, scope);
            }
            Stmt::Fn { name, .. } | Stmt::Pipeline { name, .. } => add(name, scope),
            Stmt::DestructLet { pattern, value } => {
                for name in destructured(pattern) {
                    add(&name, scope);
                }
                self.collect_expr(value, scope);
            }
            Stmt::For {
                pattern,
                iter,
                when_guard,
                body,
                else_body,
            } => {
                for name in for_names(pattern) {
                    add(&name, scope);
                }
                self.collect_expr(iter, scope);
                if let Some(guard) = when_guard {
                    self.collect_expr(guard, scope);
                }
                self.collect_stmts(body, scope);
                if let Some(else_body) = else_body {
                    self.collect_stmts(else_body, scope);
                }
            }
            Stmt::ParallelFor {
                pattern,
                iter,
                body,
            } => {
                for name in for_names(pattern) {
                    add(&name, scope);
                }
                self.collect_expr(iter, scope);
                self.collect_stmts(body, scope);
            }
            Stmt::While { condition, body } | Stmt::Unless { condition, body } => {
                self.collect_expr(condition, scope);
                self.collect_stmts(body, scope);
            }
            Stmt::Guard {
                condition,
                else_body,
            } => {
                self.collect_expr(condition, scope);
                self.collect_stmts(else_body, scope);
            }
            Stmt::Import {
                alias: Some(alias), ..
            } => add(alias, scope),
            Stmt::Import { path, alias: None } => match (self.imports)(path) {
                Some(names) => {
                    for name in names {
                        add(&name, scope);
                    }
                }
                None => scope.open = true,
            },
            Stmt::FromImport { names, .. } => {
                for name in names {
                    add(name, scope);
                }
            }
            Stmt::Enum { name, variants } => {
                add(name, scope);
                for variant in variants {
                    add(&variant.name, scope);
                }
            }
            Stmt::Struct { name, .. } | Stmt::Trait { name, .. } | Stmt::TypeAlias { name, .. } => {
                add(name, scope)
            }
            Stmt::Expr(expr) | Stmt::Yield(expr) | Stmt::Defer(expr) | Stmt::Return(Some(expr)) => {
                self.collect_expr(expr, scope)
            }
            Stmt::Stage { name, expr } => {
                add(name, scope);
                self.collect_expr(expr, scope);
            }
            Stmt::Assert { condition, message } => {
                self.collect_expr(condition, scope);
                if let Some(message) = message {
                    self.collect_expr(message, scope);
                }
            }
            // `with` binds into its own scope; `impl` methods are reached
            // through their type.
            _ => {}
        }
    }

    /// Bindings an expression makes in the enclosing body: `|> into name`,
    /// and lets inside blocks that are not function bodies.
    fn collect_expr(&self, expr: &Spanned<Expr>, scope: &mut Scope) {
        match &expr.node {
            Expr::PipeInto { value, name } => {
                scope.names.insert(name.clone());
                self.collect_expr(value, scope);
            }
            Expr::Block(stmts) => self.collect_stmts(stmts, scope),
            Expr::If {
                condition,
                then_body,
                else_body,
            } => {
                self.collect_expr(condition, scope);
                self.collect_stmts(then_body, scope);
                if let Some(else_body) = else_body {
                    self.collect_stmts(else_body, scope);
                }
            }
            Expr::TryCatch {
                body, catch_body, ..
            } => {
                self.collect_stmts(body, scope);
                self.collect_stmts(catch_body, scope);
            }
            Expr::Retry { count, delay, body } => {
                self.collect_expr(count, scope);
                if let Some(delay) = delay {
                    self.collect_expr(delay, scope);
                }
                self.collect_stmts(body, scope);
            }
            Expr::Pipe { left, right } | Expr::TapPipe { left, right } => {
                self.collect_expr(left, scope);
                self.collect_expr(right, scope);
            }
            Expr::Call { callee, args } => {
                self.collect_expr(callee, scope);
                for arg in args {
                    self.collect_expr(&arg.value, scope);
                }
            }
            Expr::Binary { left, right, .. } | Expr::NullCoalesce { left, right } => {
                self.collect_expr(left, scope);
                self.collect_expr(right, scope);
            }
            Expr::Match {
                expr: subject,
                arms,
            } => {
                self.collect_expr(subject, scope);
                for arm in arms {
                    self.collect_expr(&arm.body, scope);
                }
            }
            // Lambdas and do-blocks have scopes of their own.
            _ => {}
        }
    }

    // ── Checking ─────────────────────────────────────────────────────────

    fn is_bound(&self, name: &str) -> bool {
        self.scopes.iter().any(|scope| scope.names.contains(name))
    }

    fn in_open_scope(&self) -> bool {
        self.scopes.iter().any(|scope| scope.open)
    }

    fn push(&mut self, names: impl IntoIterator<Item = String>) {
        self.scopes.push(Scope {
            names: names.into_iter().collect(),
            open: false,
        });
    }

    fn pop(&mut self) {
        self.scopes.pop();
    }

    fn suggestion(&self, name: &str) -> Option<String> {
        let limit = bl_core::hints::suggestion_limit(name);
        let mut best: Option<(usize, &str)> = None;
        let candidates = self
            .scopes
            .iter()
            .flat_map(|scope| scope.names.iter().map(String::as_str))
            .chain(self.builtins.keys().copied());
        for candidate in candidates {
            let distance = crate::builtins::levenshtein(name, candidate);
            if distance > 0
                && distance <= limit
                && best.is_none_or(|(d, c)| distance < d || (distance == d && candidate < c))
            {
                best = Some((distance, candidate));
            }
        }
        best.map(|(_, candidate)| candidate.to_string())
    }

    fn reference(&mut self, name: &str, span: Span) {
        if self.is_bound(name) || self.builtins.contains_key(name) || self.in_open_scope() {
            return;
        }
        // A function of the `apis` package, imported on first use (see
        // `Interpreter::autoload`).
        if crate::interpreter::APIS_EXPORTS
            .binary_search(&name)
            .is_ok()
        {
            return;
        }
        if ALL_BUILTINS.lines().any(|line| line == name) {
            self.findings.push(Finding {
                kind: Kind::Name,
                severity: Severity::Warning,
                message: format!(
                    "'{name}' is not available in this build of BioLang; it needs the bl command-line tool"
                ),
                span,
            });
            return;
        }
        let mut message = format!("'{name}' is not defined");
        if let Some(suggestion) = self.suggestion(name) {
            message.push_str(&format!("; did you mean '{suggestion}'?"));
        }
        self.findings.push(Finding {
            kind: Kind::Name,
            severity: Severity::Error,
            message,
            span,
        });
    }

    fn error(&mut self, message: String, span: Span) {
        self.findings.push(Finding {
            kind: Kind::Arguments,
            severity: Severity::Error,
            message,
            span,
        });
    }

    fn warning(&mut self, message: String, span: Span) {
        self.findings.push(Finding {
            kind: Kind::Arguments,
            severity: Severity::Warning,
            message,
            span,
        });
    }

    /// Check the arguments of a call to `name`. `piped` is true for the
    /// right-hand side of `|>`, where the piped value comes first and every
    /// argument is passed by position.
    /// `r.count()` where `r` is a record whose `count` field holds a value:
    /// the call goes to the function count(r), not to the field. A field is
    /// called only when it holds a function.
    fn check_field_call(&mut self, object: &Spanned<Expr>, field: &str, span: Span) {
        let Expr::Ident(name) = &object.node else {
            return;
        };
        if self.binding_counts.get(name).copied() != Some(1) {
            return;
        }
        let holds_value = self
            .record_value_fields
            .get(name)
            .is_some_and(|fields| fields.contains(field));
        if holds_value {
            self.warning(
                format!(
                    "`{name}.{field}()` calls the function {field}({name}), not the field \
                     `{field}` of {name}, which holds a value: a call after `.` reaches a \
                     field only when the field is a function. To read the field, write \
                     `{name}.{field}`"
                ),
                span,
            );
        }
    }

    fn check_call(&mut self, name: &str, args: &[Arg], piped: bool, span: Span) {
        if args.iter().any(|arg| arg.spread) || self.in_open_scope() {
            return;
        }
        let bindings = self.binding_counts.get(name).copied().unwrap_or(0);
        // A name an `import` brought in is not counted above but still
        // shadows any builtin of the same name.
        if bindings == 0 && self.is_bound(name) {
            return;
        }
        if bindings == 0 {
            let Some(arity) = self.builtins.get(name).cloned() else {
                return;
            };
            if CHECK_THEIR_OWN_ARGUMENTS.contains(&name) {
                return;
            }
            if !piped {
                if let Some(arg_name) = args.iter().find_map(|arg| arg.name.as_deref()) {
                    self.error(
                        format!("{name}() takes positional arguments only, but got `{arg_name}:`"),
                        span,
                    );
                    return;
                }
            }
            let count = args.len() + usize::from(piped);
            let fits = match arity {
                Arity::Exact(n) => count == n,
                Arity::AtLeast(n) => count >= n,
                Arity::Range(min, max) => count >= min && count <= max,
            };
            if !fits {
                self.error(
                    format!(
                        "{name}() takes {}, but {}",
                        arity_text(&arity),
                        given_text(count)
                    ),
                    span,
                );
            }
            return;
        }
        if bindings != 1 {
            return;
        }
        let Some(params) = self.functions.get(name).cloned() else {
            return;
        };
        let (positional, named): (usize, Vec<&str>) = if piped {
            (args.len() + 1, Vec::new())
        } else {
            (
                args.iter().filter(|arg| arg.name.is_none()).count(),
                args.iter().filter_map(|arg| arg.name.as_deref()).collect(),
            )
        };
        let mut used = 0;
        let mut has_rest = false;
        for param in &params {
            if param.rest {
                has_rest = true;
                used = positional;
            } else if named.contains(&param.name.as_str()) {
            } else if used < positional {
                used += 1;
            } else if param.default.is_none() {
                self.error(
                    format!("{name}() is missing an argument for '{}'", param.name),
                    span,
                );
                return;
            }
        }
        for arg_name in &named {
            if !params.iter().any(|param| param.name == *arg_name) {
                self.warning(
                    format!("{name}() has no parameter '{arg_name}', so that argument is ignored"),
                    span,
                );
            }
        }
        if !has_rest && used < positional {
            let takes = params.len();
            self.warning(
                format!(
                    "{name}() takes {takes} {}, but {}; the extra ones are ignored",
                    if takes == 1 { "argument" } else { "arguments" },
                    given_text(positional + named.len())
                ),
                span,
            );
        }
    }

    fn stmts(&mut self, stmts: &[Spanned<Stmt>]) {
        for stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn function(
        &mut self,
        params: &[Param],
        body: &[Spanned<Stmt>],
        where_clause: Option<&Spanned<Expr>>,
    ) {
        let mut scope = Scope {
            names: params.iter().map(|p| p.name.clone()).collect(),
            open: false,
        };
        self.collect_stmts(body, &mut scope);
        self.scopes.push(scope);
        for param in params {
            if let Some(default) = &param.default {
                self.expr(default);
            }
        }
        if let Some(clause) = where_clause {
            self.expr(clause);
        }
        self.stmts(body);
        self.pop();
    }

    fn stmt(&mut self, stmt: &Spanned<Stmt>) {
        match &stmt.node {
            Stmt::Let { value, .. } | Stmt::Const { value, .. } | Stmt::NilAssign { value, .. } => {
                self.expr(value)
            }
            Stmt::Assign { name, value } => {
                self.reference(name, stmt.span);
                self.expr(value);
            }
            Stmt::IndexAssign { name, index, value } => {
                self.reference(name, stmt.span);
                self.expr(index);
                self.expr(value);
            }
            Stmt::Expr(expr)
            | Stmt::Yield(expr)
            | Stmt::Defer(expr)
            | Stmt::Return(Some(expr))
            | Stmt::Stage { expr, .. } => self.expr(expr),
            Stmt::Fn {
                params,
                body,
                where_clause,
                ..
            } => self.function(params, body, where_clause.as_ref()),
            Stmt::Pipeline { params, body, .. } => self.function(params, body, None),
            Stmt::For {
                pattern,
                iter,
                when_guard,
                body,
                else_body,
            } => {
                self.expr(iter);
                self.push(for_names(pattern));
                if let Some(guard) = when_guard {
                    self.expr(guard);
                }
                self.stmts(body);
                self.pop();
                if let Some(else_body) = else_body {
                    self.stmts(else_body);
                }
            }
            Stmt::ParallelFor {
                pattern,
                iter,
                body,
            } => {
                self.expr(iter);
                self.push(for_names(pattern));
                self.stmts(body);
                self.pop();
            }
            Stmt::While { condition, body } | Stmt::Unless { condition, body } => {
                self.expr(condition);
                self.stmts(body);
            }
            Stmt::Guard {
                condition,
                else_body,
            } => {
                self.expr(condition);
                self.stmts(else_body);
            }
            Stmt::DestructLet { value, .. } => self.expr(value),
            Stmt::Assert { condition, message } => {
                self.expr(condition);
                if let Some(message) = message {
                    self.expr(message);
                }
            }
            Stmt::Struct { fields, .. } => {
                for field in fields {
                    if let Some(default) = &field.default {
                        self.expr(default);
                    }
                }
            }
            Stmt::Impl { methods, .. } => self.stmts(methods),
            Stmt::With { expr, body } => {
                self.expr(expr);
                let mut scope = Scope::default();
                match &expr.node {
                    Expr::Record(entries)
                        if entries.iter().all(|e| matches!(e, RecordEntry::Field(..))) =>
                    {
                        for entry in entries {
                            if let RecordEntry::Field(key, _) = entry {
                                scope.names.insert(key.clone());
                            }
                        }
                    }
                    _ => scope.open = true,
                }
                self.collect_stmts(body, &mut scope);
                self.scopes.push(scope);
                self.stmts(body);
                self.pop();
            }
            Stmt::Return(None)
            | Stmt::Break
            | Stmt::Continue
            | Stmt::Import { .. }
            | Stmt::FromImport { .. }
            | Stmt::Enum { .. }
            | Stmt::Trait { .. }
            | Stmt::TypeAlias { .. } => {}
        }
    }

    fn call(&mut self, callee: &Spanned<Expr>, args: &[Arg], piped: bool, span: Span) {
        if let Expr::Ident(name) = &callee.node {
            self.reference(name, callee.span);
            self.check_call(name, args, piped, span);
        } else {
            if let Expr::Field { object, field, .. } = &callee.node {
                self.check_field_call(object, field, span);
            }
            self.expr(callee);
        }
        for arg in args {
            self.expr(&arg.value);
        }
    }

    fn expr(&mut self, expr: &Spanned<Expr>) {
        match &expr.node {
            Expr::Nil
            | Expr::Bool(_)
            | Expr::Int(_)
            | Expr::Float(_)
            | Expr::Str(_)
            | Expr::DnaLit(_)
            | Expr::RnaLit(_)
            | Expr::ProteinLit(_)
            | Expr::QualLit(_)
            | Expr::Regex { .. } => {}
            // Formula terms name columns, not variables.
            Expr::Formula(_) => {}
            Expr::Ident(name) => self.reference(name, expr.span),
            Expr::Unary { expr: inner, .. }
            | Expr::Await(inner)
            | Expr::TypeCast { expr: inner, .. } => self.expr(inner),
            Expr::PipeInto { value, .. } => self.expr(value),
            Expr::Binary { left, right, .. }
            | Expr::NullCoalesce { left, right }
            | Expr::In { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Pipe { left, right } => {
                self.expr(left);
                match &right.node {
                    Expr::Call { callee, args } => self.call(callee, args, true, right.span),
                    Expr::Ident(name) => {
                        self.reference(name, right.span);
                        self.check_call(name, &[], true, right.span);
                    }
                    _ => self.expr(right),
                }
            }
            Expr::TapPipe { left, right } => {
                self.expr(left);
                self.push(["_".to_string()]);
                self.expr(right);
                self.pop();
            }
            Expr::ThenPipe { left, var, right } => {
                self.expr(left);
                self.push([var.clone()]);
                self.expr(right);
                self.pop();
            }
            Expr::Call { callee, args } => self.call(callee, args, false, expr.span),
            Expr::Field { object, .. } => self.expr(object),
            Expr::Index { object, index } => {
                self.expr(object);
                self.expr(index);
            }
            Expr::Slice {
                object,
                start,
                end,
                step,
            } => {
                self.expr(object);
                for part in [start, end, step].into_iter().flatten() {
                    self.expr(part);
                }
            }
            Expr::Lambda { params, body } => {
                let mut scope = Scope {
                    names: params.iter().map(|p| p.name.clone()).collect(),
                    open: false,
                };
                self.collect_expr(body, &mut scope);
                self.scopes.push(scope);
                for param in params {
                    if let Some(default) = &param.default {
                        self.expr(default);
                    }
                }
                self.expr(body);
                self.pop();
            }
            Expr::DoBlock { params, body } => self.function(params, body, None),
            Expr::Block(stmts) => self.stmts(stmts),
            Expr::If {
                condition,
                then_body,
                else_body,
            } => {
                self.expr(condition);
                self.stmts(then_body);
                if let Some(else_body) = else_body {
                    self.stmts(else_body);
                }
            }
            Expr::List(items) | Expr::SetLiteral(items) | Expr::TupleLit(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            Expr::Spread(inner) => self.expr(inner),
            Expr::ChainedCmp { operands, .. } => {
                for operand in operands {
                    self.expr(operand);
                }
            }
            Expr::Record(entries) => {
                for entry in entries {
                    match entry {
                        RecordEntry::Field(_, value) | RecordEntry::Spread(value) => {
                            self.expr(value)
                        }
                    }
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, value) in fields {
                    self.expr(value);
                }
            }
            Expr::Match {
                expr: subject,
                arms,
            } => {
                self.expr(subject);
                for arm in arms {
                    let mut names = Vec::new();
                    pattern_names(&arm.pattern.node, &mut names);
                    self.push(names);
                    if let Some(guard) = &arm.guard {
                        self.expr(guard);
                    }
                    self.expr(&arm.body);
                    self.pop();
                }
            }
            Expr::TryCatch {
                body,
                error_var,
                catch_body,
            } => {
                self.stmts(body);
                self.push(error_var.clone());
                self.stmts(catch_body);
                self.pop();
            }
            Expr::StringInterp(parts) => {
                for part in parts {
                    match part {
                        StringPart::Lit(_) => {}
                        StringPart::Expr(inner) | StringPart::Formatted(inner, _) => {
                            self.expr(inner)
                        }
                    }
                }
            }
            Expr::Range { start, end, .. } => {
                self.expr(start);
                self.expr(end);
            }
            Expr::ListComp {
                expr: item,
                var,
                iter,
                condition,
            } => {
                self.expr(iter);
                self.push([var.clone()]);
                self.expr(item);
                if let Some(condition) = condition {
                    self.expr(condition);
                }
                self.pop();
            }
            Expr::MapComp {
                key,
                value,
                var,
                iter,
                condition,
            } => {
                self.expr(iter);
                self.push([var.clone()]);
                self.expr(key);
                self.expr(value);
                if let Some(condition) = condition {
                    self.expr(condition);
                }
                self.pop();
            }
            Expr::Ternary {
                value,
                condition,
                else_value,
            } => {
                self.expr(value);
                self.expr(condition);
                self.expr(else_value);
            }
            Expr::Given { arms, otherwise } => {
                for (condition, value) in arms {
                    self.expr(condition);
                    self.expr(value);
                }
                if let Some(otherwise) = otherwise {
                    self.expr(otherwise);
                }
            }
            Expr::Retry { count, delay, body } => {
                self.expr(count);
                if let Some(delay) = delay {
                    self.expr(delay);
                }
                self.stmts(body);
            }
        }
    }
}
