#!/usr/bin/env node
// Sign a release's checksums.sha256 with the release key, for `bl update`.
//
//   BIOLANG_RELEASE_SIGNING_KEY=<PKCS#8 PEM> node scripts/release/sign-checksums.mjs checksums.sha256 v1.10.0
//
// Writes checksums.sha256.sig beside it: {"keyId", "tag", "ed25519"}, the
// Ed25519 signature, base64, of "biolang-release <tag>\n" followed by the
// file's exact bytes. Naming the tag means an older release's files and
// signature cannot be served as a newer release. `bl update` installs a release
// only when that signature is by a key in crates/bl-cli/src/release-keys.txt,
// so a release whose files were replaced, checksums and all, is refused.
//
// The key must be one that file lists: a signature no BioLang trusts would
// only make every update fail, so that stops the release here instead.

import { createHash, createPrivateKey, createPublicKey, sign, verify } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const [file, tag] = process.argv.slice(2);
if (!file || !tag) {
  console.error("usage: sign-checksums.mjs <checksums.sha256> <tag>");
  process.exit(2);
}
const secret = process.env.BIOLANG_RELEASE_SIGNING_KEY;
if (!secret) {
  console.error("BIOLANG_RELEASE_SIGNING_KEY is not set, so the release cannot be signed and bl update would refuse it.");
  process.exit(1);
}

const privateKey = createPrivateKey(secret);
const publicRaw = createPublicKey(privateKey).export({ format: "der", type: "spki" }).subarray(-32);
const keyId = createHash("sha256").update(publicRaw).digest("hex").slice(0, 16);
const trusted = fs.readFileSync(path.join(repository, "crates/bl-cli/src/release-keys.txt"), "utf8")
  .split(/\r?\n/)
  .map((line) => line.trim())
  .filter((line) => line && !line.startsWith("#"))
  .map((line) => line.split(/\s+/));
if (!trusted.some(([id, key]) => id === keyId && key === publicRaw.toString("base64"))) {
  console.error(`The signing key ${keyId} is not in crates/bl-cli/src/release-keys.txt, so no BioLang would accept this signature.`);
  process.exit(1);
}

const bytes = Buffer.concat([Buffer.from(`biolang-release ${tag}\n`), fs.readFileSync(file)]);
const signature = sign(null, bytes, privateKey);
if (!verify(null, bytes, createPublicKey(privateKey), signature)) {
  console.error("The signature does not verify.");
  process.exit(1);
}
fs.writeFileSync(`${file}.sig`, `${JSON.stringify({ keyId, tag, ed25519: signature.toString("base64") })}\n`);
console.log(`Signed ${path.basename(file)} of ${tag} with key ${keyId}.`);
