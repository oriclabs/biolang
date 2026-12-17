#!/usr/bin/env node
// Writes the registry manifest and entry that let `bl install apis` (and the
// SDKs' apis.update()) fetch the apis package from the BioLang Registry.
//
//   node scripts/apis/registry-manifest.mjs <commit> <out-dir> [--needs 1.10.0]
//
// <commit> must be pushed to oriclabs/biolang: every file is downloaded from
// raw.githubusercontent.com at that commit, so its URL never changes, and its
// SHA-256 is taken from the committed bytes (what that URL serves), not from
// the working tree, whose line endings may differ.
//
// The two files written go to the biolang-registry repository:
//   <out-dir>/apis-<version>.json  -> registry/v1/manifests/packages/
//   <out-dir>/oriclabs.apis.json   -> entries/packages/ (replacing the last)
// The registry's own scripts then rebuild index.json, which records the
// manifest's SHA-256, so a changed manifest is refused by every client.
import { execFileSync } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";
import fs from "node:fs";
import path from "node:path";

// Options may come anywhere; `--needs` takes the next argument as its value.
const positional = [];
let needsOption = null;
let unsigned = false;
for (let i = 2; i < process.argv.length; i += 1) {
  const arg = process.argv[i];
  if (arg === "--needs") needsOption = process.argv[++i];
  else if (arg.startsWith("--needs=")) needsOption = arg.slice("--needs=".length);
  else if (arg === "--unsigned") unsigned = true;
  else if (arg.startsWith("--")) {
    console.error(`unknown option ${arg}`);
    process.exit(2);
  } else positional.push(arg);
}
const [commit, outDir] = positional;
if (!commit || !outDir || positional.length > 2 || (needsOption !== null && !/^\d+\.\d+\.\d+/.test(needsOption ?? ""))) {
  console.error("usage: registry-manifest.mjs <commit> <out-dir> [--needs <biolang version>] [--unsigned]");
  process.exit(2);
}

const git = (...args) => execFileSync("git", args, { maxBuffer: 64 * 1024 * 1024 });
const full = git("rev-parse", `${commit}^{commit}`).toString().trim();
const files = git("ls-tree", "-r", "--name-only", full, "packages/apis")
  .toString()
  .split("\n")
  .filter(Boolean)
  // What a script imports: the manifest, the sources and the licence/readme;
  // the tests stay in the repository.
  .filter((file) => file === "packages/apis/biolang.toml" || file.startsWith("packages/apis/src/") || /packages\/apis\/(README|LICENSE)/.test(file))
  .sort();

const toml = git("show", `${full}:packages/apis/biolang.toml`).toString();
const version = /^version\s*=\s*"([^"]+)"/m.exec(toml)?.[1];
if (!version) throw new Error("packages/apis/biolang.toml has no version");
// The floor the manifest declares (biolang = ">=x"), unless --needs says another.
const floor = /^biolang\s*=\s*">=([^"]+)"/m.exec(toml)?.[1];
const needs = needsOption ?? floor ?? version;

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const manifest = {
  schema: 1,
  kind: "package",
  id: "oriclabs/apis",
  version,
  title: "Clients for public biological databases",
  files: files.map((file) => {
    const bytes = git("show", `${full}:${file}`);
    return {
      path: file.slice("packages/apis/".length),
      url: `https://raw.githubusercontent.com/oriclabs/biolang/${full}/${file}`,
      bytes: bytes.length,
      sha256: sha256(bytes),
    };
  }),
};
const manifestText = `${JSON.stringify(manifest, null, 2)}\n`;
const manifestName = `apis-${version}.json`;

const entry = {
  schema: 1,
  kind: "package",
  id: "oriclabs/apis",
  name: "apis",
  title: manifest.title,
  summary:
    "NCBI, Ensembl, UniProt, PDB, ClinVar, gnomAD, GTEx and 20 more databases, written in BioLang. Bundled with BioLang; installing it brings fixes before the next release.",
  publisher: "oriclabs",
  version,
  status: "stable",
  verified: true,
  manifest: `https://registry.biolang.dev/v1/manifests/packages/${manifestName}`,
  manifestSha256: sha256(Buffer.from(manifestText)),
  publishedAt: new Date().toISOString().slice(0, 10),
  compatibility: { biolang: `>=${needs}`, studio: null, runtimes: ["cli", "sdk", "desktop"] },
  categories: ["api", "databases"],
  tags: ["ncbi", "ensembl", "uniprot", "clinvar", "gnomad", "gtex", "pdb", "kegg"],
  sourceRepository: "https://github.com/oriclabs/biolang",
  licence: "MIT",
  validation: "Package tests offline; every client called live once a day (api-health)",
};

// The registry's signature over the manifest's bytes. The private key is
// the release workflow's secret BIOLANG_REGISTRY_SIGNING_KEY (PKCS#8 PEM);
// BioLang checks the signature with the public half it has built in
// (crates/bl-runtime/src/registry-keys.txt). Without the key the script
// stops, unless --unsigned asks for a manifest to try locally, which no
// BioLang will install.
const secret = process.env.BIOLANG_REGISTRY_SIGNING_KEY;
if (secret) {
  const privateKey = createPrivateKey(secret);
  const raw = createPublicKey(privateKey).export({ format: "der", type: "spki" }).subarray(-32);
  entry.signature = {
    keyId: createHash("sha256").update(raw).digest("hex").slice(0, 16),
    ed25519: sign(null, Buffer.from(manifestText), privateKey).toString("base64"),
  };
} else if (!unsigned) {
  console.error("BIOLANG_REGISTRY_SIGNING_KEY is not set: no signature, so no BioLang would install this. Pass --unsigned for a local trial.");
  process.exit(2);
}

fs.mkdirSync(outDir, { recursive: true });
fs.writeFileSync(path.join(outDir, manifestName), manifestText);
fs.writeFileSync(path.join(outDir, "oriclabs.apis.json"), `${JSON.stringify(entry, null, 2)}\n`);
console.log(`apis ${version} at ${full.slice(0, 12)}: ${manifest.files.length} files, manifest ${entry.manifestSha256.slice(0, 12)}, ${entry.signature ? `signed with key ${entry.signature.keyId}` : "UNSIGNED"}`);
