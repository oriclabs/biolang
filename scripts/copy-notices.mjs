#!/usr/bin/env node
// LICENSE and THIRD_PARTY_NOTICES.md must travel with every copy of the
// engine: the notices cover code and tables compiled into it.
//
//   node scripts/copy-notices.mjs              # refresh the committed copies
//   node scripts/copy-notices.mjs --pack npm   # npm's prepack: add the notices
//   node scripts/copy-notices.mjs --unpack npm # and its postpack: remove them
//
// Committed copies are only for packages a registry or an installer packs
// from the checkout, where no step of ours runs in between (COPIES below);
// scripts/check-generated.mjs and ci.yml fail when one is stale. Everything
// else takes the files as it is packed: the release archives and C libraries
// in their workflows, npm in its prepack, NuGet from the repository root.
// The dependencies' licences, THIRD_PARTY_LICENSES.txt, are never committed:
// see dependency-licences.mjs.

import { copyFileSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { LICENCES } from "./dependency-licences.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const LICENSE = "LICENSE";
export const NOTICES = "THIRD_PARTY_NOTICES.md";

/** Committed copy -> the file at the repository root it is a copy of. */
export const COPIES = {
  "crates/bl-py/LICENSE": LICENSE,
  "crates/bl-py/THIRD_PARTY_NOTICES.md": NOTICES,
  // R's own LICENSE is the two-line form "MIT + file LICENSE" asks for; what
  // is in inst/ is installed with the package.
  "crates/bl-r/inst/THIRD_PARTY_NOTICES.md": NOTICES,
  "sdk/dart/LICENSE": LICENSE,
  "sdk/dart/THIRD_PARTY_NOTICES.md": NOTICES,
  "sdk/react-native/LICENSE": LICENSE,
  "sdk/react-native/THIRD_PARTY_NOTICES.md": NOTICES,
  "npm/LICENSE": LICENSE,
  // crates.io: the Rust SDK, and the engine crates it is built from
  // (scripts/package-crates.mjs), each of which carries the licence.
  "sdk/rust/LICENSE": LICENSE,
  "sdk/rust/THIRD_PARTY_NOTICES.md": NOTICES,
  ...Object.fromEntries([
    "bio-core", "bl-core", "bl-lexer", "bl-parser", "bl-compiler", "bl-jit", "bl-refs",
    "bl-apis", "bl-bio", "bl-seurat-compat", "bl-runtime", "bl-embed",
  ].map((name) => [`crates/${name}/LICENSE`, LICENSE])),
};

function main(args) {
  const [mode, dir] = args;
  if (mode === undefined) {
    for (const [copy, source] of Object.entries(COPIES)) {
      const to = path.join(root, copy);
      mkdirSync(path.dirname(to), { recursive: true });
      copyFileSync(path.join(root, source), to);
    }
    return;
  }
  if (!["--pack", "--unpack"].includes(mode) || !dir) {
    throw new Error("usage: copy-notices.mjs [--pack DIR | --unpack DIR]");
  }
  const to = path.join(root, dir, NOTICES);
  if (mode === "--pack") copyFileSync(path.join(root, NOTICES), to);
  else for (const name of [NOTICES, LICENCES]) rmSync(path.join(root, dir, name), { force: true });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
