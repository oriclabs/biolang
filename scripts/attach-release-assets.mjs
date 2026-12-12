#!/usr/bin/env node
// Attaches files to a GitHub release without ever changing one it has:
//
//   node scripts/attach-release-assets.mjs v1.9.0 out
//
// The published Dart and React Native packages hold the SHA-256 of the
// release's libraries, so replacing one breaks every later install. A file
// the release lacks is uploaded, one it has with the same content is left,
// and if any differs nothing at all is uploaded. That makes "Re-run failed
// jobs" safe, and stops "Re-run all jobs", which builds new files.
//
// Needs the GitHub CLI, signed in (GH_TOKEN), and GITHUB_REPOSITORY.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");
/** Uploaded last, so the list never names a file that is not there yet. */
const isList = (name) => name.endsWith(".sha256");

/**
 * Sorts local files into those to upload, to leave, and that differ.
 * `local` and `remote` map a name to its SHA-256; a remote value of null is
 * an upload that never finished, which may be replaced.
 */
export function plan(local, remote) {
  const result = { upload: [], same: [], differs: [] };
  for (const [name, hash] of local) {
    if (!remote.has(name) || remote.get(name) === null) result.upload.push(name);
    else if (remote.get(name) === hash) result.same.push(name);
    else result.differs.push(name);
  }
  result.upload.sort((a, b) => isList(a) - isList(b) || a.localeCompare(b));
  return result;
}

/** `gh` runs the GitHub CLI with the arguments it is given and returns stdout. */
export function attach({ tag, dir, gh, log = console.log }) {
  // `gh release view` finds a draft as well as a published release.
  const { assets } = JSON.parse(gh(["release", "view", tag, "--json", "assets"]));
  const local = new Map(readdirSync(dir).map((name) => [name, sha256(path.join(dir, name))]));
  const remote = new Map();
  for (const { name, state, digest } of assets) {
    if (!local.has(name)) continue;
    if (state && state !== "uploaded") {
      remote.set(name, null);
    } else if (digest?.startsWith("sha256:")) {
      remote.set(name, digest.slice("sha256:".length));
    } else {
      // An older gh, or an asset GitHub keeps no digest for.
      const at = mkdtempSync(path.join(os.tmpdir(), "biolang-asset-"));
      try {
        gh(["release", "download", tag, "--pattern", name, "--dir", at]);
        remote.set(name, sha256(path.join(at, name)));
      } finally {
        rmSync(at, { recursive: true, force: true });
      }
    }
  }
  const { upload, same, differs } = plan(local, remote);
  if (differs.length) {
    throw new Error(
      `release ${tag} already has ${differs.join(", ")} with other content, so nothing was uploaded. ` +
      "Published packages hold the SHA-256 of these files. To finish a release that failed part way, " +
      "use \"Re-run failed jobs\", which keeps the files already built, not \"Re-run all jobs\". " +
      "Only if no package has been published from this release, delete those assets by hand and run this again.",
    );
  }
  for (const name of same) log(`already there: ${name}`);
  for (const name of upload) {
    // --clobber only ever replaces an upload that did not finish.
    const unfinished = remote.has(name) ? ["--clobber"] : [];
    gh(["release", "upload", tag, path.join(dir, name), ...unfinished]);
    log(`attached: ${name}`);
  }
  return { upload, same };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [tag, dir] = process.argv.slice(2);
  const repository = process.env.GITHUB_REPOSITORY;
  if (!tag || !dir || !repository) {
    console.error("usage: GITHUB_REPOSITORY=owner/name attach-release-assets.mjs TAG DIR");
    process.exit(2);
  }
  try {
    attach({
      tag,
      dir,
      gh: (args) => execFileSync("gh", [...args, "-R", repository], { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 }),
    });
  } catch (error) {
    console.error(`${process.env.GITHUB_ACTIONS ? "::error::" : ""}${error.message}`);
    process.exit(1);
  }
}
