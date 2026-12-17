#!/usr/bin/env node
// Make the BioLang Registry's signing key, or with --release the key that
// signs each release's checksums.sha256: an Ed25519 pair.
//
//   node scripts/registry/make-signing-key.mjs [--release] [--repo oriclabs/biolang] [--backup <file>]
//
// The two are separate keys with separate secrets, so a leak of one does
// not let anyone sign the other's files:
//   registry  BIOLANG_REGISTRY_SIGNING_KEY  crates/bl-runtime/src/registry-keys.txt
//   release   BIOLANG_RELEASE_SIGNING_KEY   crates/bl-cli/src/release-keys.txt
//
// The private half goes straight from memory into the repository's Actions
// secret BIOLANG_REGISTRY_SIGNING_KEY (through `gh secret set`, on its
// standard input). It is never printed, and written to disk only with
// --backup, for a copy to keep in a password manager: without any copy, a
// lost secret means a new key and a BioLang release that trusts it.
//
// The public half is added to crates/bl-runtime/src/registry-keys.txt, which
// is built into BioLang; commit that change. Every BioLang built from then on
// checks registry packages against it.
//
// Run by the repository's owner, on their own machine. Running it again makes
// a new key and replaces the secret; the old public key stays in the list
// until no supported release needs it.

import { execFileSync } from "node:child_process";
import { createHash, generateKeyPairSync } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
let keysFile = path.join(repository, "crates/bl-runtime/src/registry-keys.txt");
let secretName = "BIOLANG_REGISTRY_SIGNING_KEY";

let repo = "oriclabs/biolang";
let backup = null;
for (let i = 2; i < process.argv.length; i += 1) {
  const arg = process.argv[i];
  if (arg === "--release") {
    keysFile = path.join(repository, "crates/bl-cli/src/release-keys.txt");
    secretName = "BIOLANG_RELEASE_SIGNING_KEY";
  } else if (arg === "--repo") repo = process.argv[++i];
  else if (arg === "--backup") backup = process.argv[++i];
  else {
    console.error("usage: make-signing-key.mjs [--release] [--repo owner/name] [--backup <file>]");
    process.exit(2);
  }
}
if (backup && fs.existsSync(backup)) {
  console.error(`${backup} exists; choose a new file for the backup.`);
  process.exit(2);
}

const { publicKey, privateKey } = generateKeyPairSync("ed25519");
const pem = privateKey.export({ format: "pem", type: "pkcs8" });
const raw = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
const id = createHash("sha256").update(raw).digest("hex").slice(0, 16);

// The secret first: if gh fails, nothing else has changed.
execFileSync("gh", ["secret", "set", secretName, "--repo", repo], {
  input: pem,
  stdio: ["pipe", "inherit", "inherit"],
});
if (backup) fs.writeFileSync(backup, pem, { mode: 0o600 });

const line = `${id} ${raw.toString("base64")}\n`;
const current = fs.readFileSync(keysFile, "utf8");
fs.writeFileSync(keysFile, current.endsWith("\n") ? current + line : `${current}\n${line}`);

console.log(`Key ${id}: the private half is the secret ${secretName} of ${repo}${backup ? `, with a backup in ${backup}` : ""}.`);
console.log(`Its public half is now in ${path.relative(repository, keysFile)}; commit it.`);
