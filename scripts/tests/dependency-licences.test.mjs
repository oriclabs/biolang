// node --test scripts/tests/*.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { alternatives, choose, licencesIn, render, standardLibrary } from "../dependency-licences.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const standard = (id) => readFileSync(path.join(root, "scripts/licences", `${id}.txt`), "utf8");
const MIT = standard("MIT").replace("<copyright holders>", "A");
const APACHE = standard("Apache-2.0");
const crate = (over) => ({ id: "x 1.0.0", name: "x", licence: "MIT", authors: [], url: "https://x", files: [], ...over });
const names = (choice) => choice.files.map((f) => f.name);

test("licence expressions, with the old slash and nesting", () => {
  assert.deepEqual(alternatives("MIT/Apache-2.0"), [["MIT"], ["Apache-2.0"]]);
  assert.deepEqual(alternatives("(MIT OR Apache-2.0) AND Unicode-3.0"), [["MIT", "Unicode-3.0"], ["Apache-2.0", "Unicode-3.0"]]);
  assert.deepEqual(alternatives("Apache-2.0 WITH LLVM-exception OR MIT"), [["Apache-2.0 WITH LLVM-exception"], ["MIT"]]);
  assert.throws(() => alternatives("(MIT"));
  assert.throws(() => alternatives("MIT Apache-2.0"));
});

test("each standard text is recognised as its own licence", () => {
  for (const id of ["MIT", "Apache-2.0", "BSL-1.0", "CC0-1.0"]) assert.deepEqual([...licencesIn(standard(id))], [id]);
});

test("of a choice MIT is taken, and only the other's text is left out", () => {
  const files = [
    { name: "LICENSE-APACHE", text: APACHE },
    { name: "LICENSE-MIT", text: MIT },
    { name: "NOTICE", text: "Contains parts of Y." },
    { name: "LICENSE-THIRD-PARTY", text: "GNU General Public License" },
  ];
  assert.deepEqual(names(choose("MIT OR Apache-2.0", files)), ["LICENSE-MIT", "NOTICE", "LICENSE-THIRD-PARTY"]);
  // Both apply: both stay.
  assert.deepEqual(names(choose("MIT AND Apache-2.0", files.slice(0, 2))), ["LICENSE-APACHE", "LICENSE-MIT"]);
  // A crate that ships only the Apache text is taken under that.
  const only = choose("MIT OR Apache-2.0", files.slice(0, 1));
  assert.deepEqual([only.chosen, only.missing, names(only)], [["Apache-2.0"], [], ["LICENSE-APACHE"]]);
});

test("a crate without a licence file gets the standard text with its authors, and is reported", () => {
  const { text, report } = render([crate({ authors: ["Ann <a@example.org>", "Bo"] })]);
  assert.match(text, /Copyright \(c\) Ann, Bo\n/);
  assert.doesNotMatch(text, /example\.org/);
  assert.deepEqual(report.withoutFile, ["x 1.0.0: MIT"]);
  assert.deepEqual(report.problems, []);
});

test("identical texts are given once, above them every crate", () => {
  const files = [{ name: "LICENSE", text: MIT }];
  const { text, texts } = render([crate({ files }), crate({ id: "y 2.0.0", name: "y", files: [{ name: "LICENSE", text: MIT.replaceAll("\n", "\r\n") }] })]);
  assert.equal(texts, 1);
  assert.match(text, /\nx 1\.0\.0, y 2\.0\.0\n=+\n\nMIT License\n/);
});

test("no text, no licence, or a licence deny.toml does not allow stops the build", () => {
  const problems = (over) => render([crate(over)], "", new Set(["MIT", "ISC"])).report.problems;
  assert.match(problems({ licence: "ISC" })[0], /no licence text \(ISC\)/);
  assert.match(problems({ licence: null })[0], /none declared/);
  assert.match(problems({ licence: "BSL-1.0" })[0], /not allowed by deny\.toml/);
});

test("a part under a licence the crate does not declare is pointed out", () => {
  const files = [{ name: "LICENSE", text: MIT }, { name: "NOTICE", text: "Mozilla Public License Version 2.0" }];
  assert.deepEqual(render([crate({ files })]).report.lookAt, ["x 1.0.0: NOTICE also holds or names MPL-2.0"]);
});

test("the standard library's crates are read from the toolchain's page", () => {
  const block = (name) =>
    `<h3>📦 ${name}</h3>\n<p><b>URL:</b> <a href="u">https://u</a></p>\n<p><b>Authors:</b> Z &#60;z@z&#62;</p>\n<p><b>License:</b> MIT</p>` +
    `<details><summary><code>LICENSE-MIT</code></summary><pre>\nA &#38; B</pre></details>`;
  const { list, account } = standardLibrary(
    `<h2 id="in-tree-files">In-tree files</h2><p>core</p><h2 id="out-of-tree-dependencies">O</h2>${block("cfg-if-1.0.1")}${block("wasi-0.14.4+wasi-0.2.4")}`,
    "rustc 1",
  );
  assert.deepEqual(list.map((c) => c.id), ["cfg-if 1.0.1 (in the Rust standard library)"]); // WASI is not a target
  assert.deepEqual(list[0].files, [{ name: "LICENSE-MIT", text: "A & B" }]);
  assert.match(account, /rustc 1[\s\S]*core/);
  assert.throws(() => standardLibrary("<html></html>", "rustc 1"), /not laid out/);
});
