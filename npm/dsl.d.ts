/** A JavaScript value written into BioLang code as a literal: null and undefined are nil. */
export type BioPrimitive = null | undefined | boolean | number | bigint | string;
/**
 * What the builders take as a value: a primitive, an expression, or a list or
 * object of them, written as a BioLang list or record. A string is data
 * (quoted), never code; a whole number is an Int.
 */
export type BioArgument =
  | BioPrimitive
  | BioExpression
  | BioArgument[]
  | { [key: string]: BioArgument };
/** The parameter of a `lambda()`: reading a property gives the field of that name, as `row.depth`. */
export type BioRow = BioExpression & { readonly [field: string]: BioExpression };

/**
 * A piece of BioLang code, built from JavaScript without running it. The
 * methods build larger expressions; JavaScript operators do not, so use
 * `.eq()`, `.and()` and the rest. Run it with a session or SOMER executor.
 *
 * ```ts
 * import { call, ref } from "biolang/dsl";
 *
 * const expr = call("mean", ref("depths")).gt(30);
 * expr.toBioLang();   // (mean(depths) > 30)
 * bl.run(expr);
 * ```
 */
export class BioExpression {
  /** The BioLang source of the expression. */
  readonly source: string;
  /** The BioLang source of the expression. */
  toBioLang(): string;
  /** Pipes the value through each stage in turn, as value then each stage after a pipe operator. */
  pipe(...stages: BioArgument[]): BioExpression;
  /** A field of the value, by name. */
  field(name: string): BioExpression;
  /** An item of the value, by index or key. */
  at(index: BioArgument): BioExpression;
  /** Equal to other. */
  eq(other: BioArgument): BioExpression;
  /** Not equal to other. */
  ne(other: BioArgument): BioExpression;
  /** Greater than other. */
  gt(other: BioArgument): BioExpression;
  /** Greater than or equal to other. */
  gte(other: BioArgument): BioExpression;
  /** Less than other. */
  lt(other: BioArgument): BioExpression;
  /** Less than or equal to other. */
  lte(other: BioArgument): BioExpression;
  /** Both this and other. */
  and(other: BioArgument): BioExpression;
  /** Either this or other. */
  or(other: BioArgument): BioExpression;
  /** This plus other. */
  add(other: BioArgument): BioExpression;
  /** This minus other. */
  sub(other: BioArgument): BioExpression;
  /** This times other. */
  mul(other: BioArgument): BioExpression;
  /** This divided by other. */
  div(other: BioArgument): BioExpression;
  /** This to the power of other. */
  pow(other: BioArgument): BioExpression;
  /** Not this. */
  not(): BioExpression;
  /** Minus this. */
  neg(): BioExpression;
  /** The items or rows for which predicate is true. */
  filter(predicate: BioArgument): BioExpression;
  /** One column of a table, by name. */
  column(name: string): BioExpression;
  /** Only these columns of a table. */
  select(...names: string[]): BioExpression;
  /** The first items or rows; 6 by default. */
  head(count?: number): BioExpression;
  /** The mean. */
  mean(): BioExpression;
  /** The median. */
  median(): BioExpression;
  /** A summary. */
  summary(): BioExpression;
  /** A histogram plot, with the options of the histogram builtin. */
  histogram(options?: Record<string, BioArgument>): BioExpression;
  /**
   * Runs the expression with a session or SOMER executor and returns what its run() gives.
   *
   * @throws TypeError when executor has no run method.
   */
  run(executor: { run(source: BioExpression, options?: unknown): unknown }, options?: unknown): unknown;
  /** The same as run(). */
  runOn(executor: { run(source: BioExpression, options?: unknown): unknown }, options?: unknown): unknown;
}

/** BioLang statements and expressions in order, as one program; from `program()`. */
export class BioProgram {
  /** The BioLang source, one statement a line. */
  readonly source: string;
  /** The BioLang source, one statement a line. */
  toBioLang(): string;
  /**
   * Runs the program with a session or SOMER executor and returns what its run() gives.
   *
   * @throws TypeError when executor has no run method.
   */
  run(executor: { run(source: BioProgram, options?: unknown): unknown }, options?: unknown): unknown;
  /** The same as run(). */
  runOn(executor: { run(source: BioProgram, options?: unknown): unknown }, options?: unknown): unknown;
}

/** A BioLang statement (let, if, for and the like), which is not a value; put it in a `program()`. */
export class BioStatement {
  /** The BioLang source of the statement. */
  readonly source: string;
  /** The BioLang source of the statement. */
  toBioLang(): string;
}

/** BioLang source as an expression, as it is: trusted code, not data. */
export function raw(source: string): BioExpression;
/** The variable `name`. */
export function ref(name: string): BioExpression;
/** A JavaScript value as a BioLang literal; a string is quoted, so this is the way to put data in. */
export function literal(value: BioArgument): BioExpression;
/** The Float `value`, even when it is whole: `floatLiteral(2)` is `2.0`, where `literal(2)` is the Int `2`. */
export function floatLiteral(value: number): BioExpression;
/** A call of the builtin or function `name`; use `named()` and `spread()` for named and spread arguments. */
export function call(name: string, ...args: BioArgument[]): BioExpression;
/**
 * A one-parameter lambda, `|parameter| ...`, built by a JavaScript function
 * that gets the parameter as an expression. JavaScript operators such as
 * `===` and `&&` cannot build it; use `.eq()` and `.and()`.
 *
 * ```ts
 * call("filter", ref("rows"), lambda("row", (row) => row.depth.gte(30)));
 * ```
 *
 * @throws TypeError when the builder returns something else, or builds an expression it then drops.
 */
export function lambda(parameter: string, build: (value: BioRow) => BioExpression): BioExpression;
/** A program of the items in order. String items are trusted raw BioLang statements; use literal() for data. */
export function program(...items: Array<BioExpression | BioStatement | BioProgram | string | Array<BioExpression | BioStatement>>): BioProgram;
/** `let name = value`. */
export function let_(name: string, value: BioArgument): BioStatement;
/** `name = value`. */
export function assign(name: string, value: BioArgument): BioStatement;
/** `return value`, or a bare `return`. */
export function return_(value?: BioArgument): BioStatement;
/** `if condition { ... } else { ... }`; each branch is a statement or a list of them. */
export function if_(condition: BioArgument, thenBranch: unknown, elseBranch?: unknown): BioStatement;
/**
 * `for pattern in iterable { ... }`. The pattern is a name, or one of
 * `listPattern()`, `recordPattern()` and `tuplePattern()`; `options.when`
 * adds a guard and `options.elseBody` runs when there were no items.
 */
export function for_(pattern: string | object, iterable: BioArgument, body: unknown, options?: object): BioStatement;
/** `while condition { ... }`. */
export function while_(condition: BioArgument, body: unknown): BioStatement;
/**
 * `fn name(parameters) { ... }`; a parameter is a name or a `param()`.
 * `options.async` and `options.generator` make it `async fn` or `fn*`.
 */
export function function_(name: string, parameters: Array<string | object>, body: unknown, options?: object): BioStatement;
/** `pipeline name(parameters) { ... }`. */
export function pipeline_(name: string, parameters: Array<string | object>, body: unknown): BioStatement;
/** An expression used as a statement. */
export function expr_(value: BioArgument): BioStatement;
/** `const name = value`. */
export function const_(name: string, value: BioArgument): BioStatement;
/** `name[index] = value`. */
export function indexAssign(name: string, index: BioArgument, value: BioArgument): BioStatement;
/** `break`. */
export function break_(): BioStatement;
/** `continue`. */
export function continue_(): BioStatement;
/** `yield value`, in a generator function. */
export function yield_(value: BioArgument): BioStatement;
/** `defer value`: run when the enclosing function returns. */
export function defer_(value: BioArgument): BioStatement;
/** `assert condition, message`. */
export function assert_(condition: BioArgument, message?: BioArgument): BioStatement;
/** `import "path"`, or `import "path" as alias`. */
export function import_(path: string, alias?: string | null): BioStatement;
/** `from "path" import a, b`. */
export function fromImport(path: string, names: string[]): BioStatement;
/** `name ?= value`: sets name only when it is nil. */
export function nilAssign(name: string, value: BioArgument): BioStatement;
/**
 * A unary operation: "-", "!" or "not".
 *
 * @throws TypeError for another operator.
 */
export function unary(operator: string, value: BioArgument): BioExpression;
/**
 * A binary operation, such as "+", "==", "and" or "++"; "&&" and "||" are written as and and or.
 *
 * @throws TypeError for an operator BioLang does not have.
 */
export function binary(operator: string, left: BioArgument, right: BioArgument): BioExpression;
/** `left |> right`: left becomes the first argument of the call on the right. */
export function pipe(left: BioArgument, right: BioArgument): BioExpression;
/** `left |>> right`: runs right on left for its effect, and gives left. */
export function tapPipe(left: BioArgument, right: BioArgument): BioExpression;
/** `value |> into name`: binds the value to a variable. */
export function pipeInto(value: BioArgument, name: string): BioExpression;
/** `object.name`, or `object?.name` (nil for a nil object) when optional is true. */
export function field(object: BioArgument, name: string, optional?: boolean): BioExpression;
/** `object[key]`. */
export function index(object: BioArgument, key: BioArgument): BioExpression;
/** `object[start:end:step]`; a part left null is left out. */
export function slice(object: BioArgument, start?: BioArgument, end?: BioArgument, step?: BioArgument): BioExpression;
/** A named argument, `name: value`, for `call()`, `callExpr()` and `invoke()`. */
export function named(name: string, value: BioArgument): object;
/** A spread argument or list item, `...value`. */
export function spread(value: BioArgument): object;
/** A call of the function `name` with a list of arguments. */
export function callExpr(name: string, args?: unknown[]): BioExpression;
/** A call of a function by name, or of any expression that gives a function. */
export function invoke(callee: string | BioExpression, args?: unknown[]): BioExpression;
/** A lambda of any number of parameters around a body expression. Structural frontend helper; authored callbacks should use lambda(). */
export function lambdaExpr(parameters: unknown[], body: BioArgument): BioExpression;
/** A block `{ ... }` of statements, whose value is that of the last. */
export function blockExpr(body: unknown): BioExpression;
/** `if` as an expression, which gives the value of the branch taken. */
export function ifExpr(condition: BioArgument, thenBody: unknown, elseBody?: unknown): BioExpression;
/** `try { ... } catch error { ... }`; errorVariable null leaves the error unnamed. */
export function tryCatch(body: unknown, errorVariable: string | null, catchBody: unknown): BioExpression;
/** Plain text for `stringInterp()`. */
export function stringText(value: string): object;
/** A value shown in its default form, for `stringInterp()`. */
export function stringValue(value: BioArgument): object;
/**
 * A value shown with a format spec such as ".2f", ">8" or "e", for `stringInterp()`.
 *
 * @throws TypeError for a spec BioLang does not support.
 */
export function stringFormatted(value: BioArgument, spec: string): object;
/** A string made of text and values, as an f-string. */
export function stringInterp(parts: object[]): BioExpression;
/** The match pattern `_`, which matches anything. */
export function wildcardPattern(): object;
/** A match pattern for one value: nil, a boolean, a number, a string, or a `floatLiteral()` literal. */
export function literalPattern(value: BioPrimitive | BioExpression): object;
/** A match pattern that matches anything and binds it to name. */
export function identPattern(name: string): object;
/** A match pattern for an enum variant, binding its values to names. */
export function enumPattern(name: string, bindings?: string[]): object;
/** A match pattern for a value of a type, as `Int(n)`, binding it to a name. */
export function typePattern(name: string, binding?: string | null): object;
/** A match pattern that matches when any of the patterns does. */
export function orPattern(patterns: object[]): object;
/** One arm of a `matchExpr()`: a pattern, an optional guard, and the value it gives. */
export function matchArm(pattern: object, body: BioArgument, guard?: BioArgument | null): object;
/**
 * `match value { ... }` over arms from `matchArm()`.
 *
 * @throws TypeError for an arm not made by matchArm().
 */
export function matchExpr(value: BioArgument, arms: object[]): BioExpression;
/** A field of a `record()`, `name: value`. */
export function fieldEntry(name: string, value: BioArgument): object;
/** A spread into a `record()`, `...value`, which copies its fields. */
export function spreadEntry(value: BioArgument): object;
/** A record from `fieldEntry()` and `spreadEntry()` entries. */
export function record(entries: object[]): BioExpression;
/** A formula, `~value`, as statistical models take. */
export function formula(value: BioArgument): BioExpression;
/** `left ?? right`: right when left is nil. */
export function coalesce(left: BioArgument, right: BioArgument): BioExpression;
/** `start..end`, or `start..=end` with `options.inclusive`. */
export function range(start: BioArgument, end: BioArgument, options?: object): BioExpression;
/** `value if condition else fallback`. */
export function ternary(condition: BioArgument, value: BioArgument, fallback: BioArgument): BioExpression;
/** `left in right`, or `left not in right` with `options.negated`. */
export function in_(left: BioArgument, right: BioArgument, options?: object): BioExpression;
/** `value as target`, a conversion to the type named target. */
export function cast(value: BioArgument, target: string): BioExpression;
/** A tuple of the values. */
export function tuple(values: BioArgument[]): BioExpression;
/** A set of the values, `#{...}`. */
export function set(values: BioArgument[]): BioExpression;
/** A DNA literal of the letters. */
export function dna(value: string): BioExpression;
/** An RNA literal of the letters. */
export function rna(value: string): BioExpression;
/** A protein literal of the letters. */
export function protein(value: string): BioExpression;
/** A quality literal of Phred+33 characters, as in a FASTQ record. */
export function quality(value: string): BioExpression;
/** A function parameter: `options.default` gives it a default value and `options.rest` gathers the remaining arguments. */
export function param(name: string, options?: object): object;
/** A `for_()` pattern `[a, b]` that takes a list apart. */
export function listPattern(names: string[]): object;
/** A `for_()` pattern `{a, b}` that takes fields of a record. */
export function recordPattern(names: string[]): object;
/** A `for_()` pattern `(a, b)` that takes a tuple apart. */
export function tuplePattern(names: string[]): object;
/** The BioLang source of code or a builder. String values are trusted raw BioLang source; use literal() for data. */
export function sourceOf(value: string | BioExpression | BioStatement | BioProgram): string;
