// The TextMate grammar, run through the same engine VS Code uses
// (vscode-textmate with Oniguruma).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const vsctm = require("vscode-textmate");
const oniguruma = require("vscode-oniguruma");

const here = path.dirname(fileURLToPath(import.meta.url));
const extension = path.resolve(here, "..");
const repository = path.resolve(extension, "..", "..");
const grammarText = readFileSync(path.join(extension, "syntaxes", "biolang.tmLanguage.json"), "utf8");

const wasm = readFileSync(require.resolve("vscode-oniguruma/release/onig.wasm")).buffer;
const onigLib = oniguruma.loadWASM(wasm).then(() => ({
  createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
  createOnigString: (s) => new oniguruma.OnigString(s),
}));
const registry = new vsctm.Registry({
  onigLib,
  loadGrammar: async (scopeName) =>
    scopeName === "source.biolang" ? vsctm.parseRawGrammar(grammarText, "biolang.tmLanguage.json") : null,
});
const grammar = await registry.loadGrammar("source.biolang");

// Tokens of a source, as [text, innermost scope] for each non-blank token.
function tokens(source) {
  let state = vsctm.INITIAL;
  const out = [];
  for (const line of source.split("\n")) {
    const result = grammar.tokenizeLine(line, state);
    for (const token of result.tokens) {
      const text = line.slice(token.startIndex, token.endIndex);
      if (text.trim()) out.push([text, token.scopes[token.scopes.length - 1]]);
    }
    state = result.ruleStack;
  }
  return out;
}

function scopeOf(source, text) {
  const found = tokens(source).find(([t]) => t === text);
  assert.ok(found, `no token ${JSON.stringify(text)} in ${JSON.stringify(source)}`);
  return found[1];
}

test("every keyword the lexer knows is highlighted as a keyword", () => {
  const token = readFileSync(path.join(repository, "crates", "bl-lexer", "src", "token.rs"), "utf8");
  const block = token.slice(token.indexOf("keywords! {"), token.indexOf("}", token.indexOf("keywords! {")));
  const keywords = [...block.matchAll(/"([a-z_]+)"\s*=>/g)].map((m) => m[1]);
  assert.ok(keywords.length > 40, `found only ${keywords.length} keywords in token.rs`);
  for (const keyword of keywords) {
    const scope = scopeOf(keyword, keyword);
    assert.match(scope, /^(keyword|storage|constant\.language)\./, `${keyword} is ${scope}`);
  }
});

test("comments, doc comments and set literals", () => {
  assert.equal(scopeOf("# a note", "# a note"), "comment.line.number-sign.biolang");
  assert.equal(scopeOf("## Counts reads.", "## Counts reads."), "comment.line.documentation.biolang");
  assert.equal(scopeOf("let s = #{1, 2}", "#{"), "punctuation.definition.set.begin.biolang");
});

test("strings: plain, raw, triple-quoted and f-strings with interpolation", () => {
  assert.equal(scopeOf('let p = "data/reads.fq"', "data/reads.fq"), "string.quoted.double.biolang");
  // A raw string has no escapes: the backslash is text, not the start of \d.
  assert.equal(scopeOf('let p = r"C:\\data"', 'C:\\data'), "string.quoted.raw.biolang");
  assert.equal(scopeOf('let s = "a\\tb"', "\\t"), "constant.character.escape.biolang");
  const f = tokens('println(f"GC {round(gc, 2)} of {n:.1f}")');
  assert.deepEqual(f.find(([t]) => t === "round"), ["round", "entity.name.function.call.biolang"]);
  assert.ok(f.some(([t, s]) => t === ":.1f" && s === "storage.modifier.format.biolang"), JSON.stringify(f));
  assert.equal(scopeOf('"""\nline one\n"""', "line one"), "string.quoted.triple.biolang");
});

test("sequence literals", () => {
  assert.equal(scopeOf('let s = dna"ATGCGC"', "dna"), "storage.type.sequence.biolang");
  assert.equal(scopeOf('let s = dna"ATGCGC"', "ATGCGC"), "string.unquoted.sequence.biolang");
  assert.equal(scopeOf('protein"MKV"', "MKV"), "string.unquoted.sequence.biolang");
  assert.equal(scopeOf('qual"IIII#"', "IIII#"), "string.unquoted.sequence.biolang");
});

test("a regex literal where a value is expected, division elsewhere", () => {
  assert.equal(scopeOf('let m = matches(s, /AT+G/i)', "AT+G"), "string.regexp.biolang");
  assert.equal(scopeOf('let m = matches(s, /AT+G/i)', "i"), "keyword.other.regex-flags.biolang");
  const division = tokens("let r = total / count");
  assert.ok(division.some(([t, s]) => t === "/" && s === "keyword.operator.arithmetic.biolang"), JSON.stringify(division));
  assert.ok(!division.some(([, s]) => s.startsWith("string.regexp")), JSON.stringify(division));
});

test("pipes, ranges, null handling and arrows", () => {
  const source = "reads |> filter(|r| r.q >= 30) |>> print |> map(|x| x ?? 0)";
  assert.equal(scopeOf(source, "|>"), "keyword.operator.pipe.biolang");
  assert.equal(scopeOf(source, "|>>"), "keyword.operator.pipe.biolang");
  assert.equal(scopeOf(source, "??"), "keyword.operator.null-coalescing.biolang");
  assert.equal(scopeOf(source, ">="), "keyword.operator.comparison.biolang");
  assert.equal(scopeOf("for i in 1..=10 { }", "..="), "keyword.operator.range.biolang");
  assert.equal(scopeOf("match x { 1 => \"a\" }", "=>"), "keyword.operator.arrow.biolang");
});

test("function definitions, calls, types and numbers", () => {
  const source = "fn gc_ratio(seq: DNA) -> Float { gc_content(seq) * 1.5e2 + 0x1F + 1_000 }";
  assert.equal(scopeOf(source, "fn"), "storage.type.function.biolang");
  assert.equal(scopeOf(source, "gc_ratio"), "entity.name.function.biolang");
  assert.equal(scopeOf(source, "gc_content"), "entity.name.function.call.biolang");
  assert.equal(scopeOf(source, "DNA"), "entity.name.type.biolang");
  assert.equal(scopeOf(source, "1.5e2"), "constant.numeric.float.biolang");
  assert.equal(scopeOf(source, "0x1F"), "constant.numeric.hex.biolang");
  assert.equal(scopeOf(source, "1_000"), "constant.numeric.integer.biolang");
});

test("the language book's examples tokenise without an unclosed string swallowing the rest", () => {
  // A grammar mistake usually shows as a string or regex that never ends, so
  // that everything after it is one scope. Every example in the book has to
  // come back to source.biolang at the end of each block.
  const bookDir = path.join(repository, "books", "language", "src");
  let blocks = 0;
  for (const file of ["ch02-bio-literals.md", "ch05-pipes-transforms.md", "ch09-file-io.md", "ch14-statistics-linalg.md"]) {
    const markdown = readFileSync(path.join(bookDir, file), "utf8").replace(/\r\n/g, "\n");
    for (const match of markdown.matchAll(/^```(?:bio|biolang|bl)\n([\s\S]*?)\n```$/gm)) {
      blocks += 1;
      let state = vsctm.INITIAL;
      for (const line of match[1].split("\n")) state = grammar.tokenizeLine(line, state).ruleStack;
      const tail = grammar.tokenizeLine("let after = 1", state).tokens;
      const scopes = tail[0].scopes;
      assert.deepEqual(scopes, ["source.biolang", "storage.type.biolang"], `${file}: a block leaves ${scopes.join(" ")} open:\n${match[1].slice(0, 400)}`);
    }
  }
  assert.ok(blocks > 20, `only ${blocks} blocks found`);
});
