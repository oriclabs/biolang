// The private name a package is imported under, against the names every SDK
// shares (sdk/conformance/cases.json, package_aliases).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { packageAlias } from "../session.js";

const { names } = JSON.parse(
  readFileSync(new URL("../../sdk/conformance/cases.json", import.meta.url), "utf8"),
).package_aliases;

test("each package has an alias of its own", () => {
  for (const [name, alias] of Object.entries(names)) assert.equal(packageAlias(name), alias, name);
  assert.equal(new Set(Object.keys(names).map(packageAlias)).size, Object.keys(names).length);
});
