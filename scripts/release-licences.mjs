// THIRD_PARTY_LICENSES.txt for the packages that carry no engine of their own
// but download a release's: the Dart and React Native ones. It is the file
// that release attached beside its libraries (dependency-licences.mjs made it
// from the Cargo.lock they were built with), taken from where the release's
// checksum list is and checked against it.

import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { LICENCES } from "./dependency-licences.mjs";

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

/**
 * Puts the file in `packageDir`. `checksums` is where `checksumsText` came
 * from, a URL or a path. Returns what to record, {name, sha256}, or null
 * when the list does not have it.
 */
export async function takeLicences(checksums, checksumsText, packageDir) {
  const expected = checksumsText.match(new RegExp(`^([0-9a-fA-F]{64})\\s+\\*?${LICENCES.replaceAll(".", "\\.")}\\s*$`, "m"))?.[1].toLowerCase();
  if (!expected) return null;
  let bytes;
  if (/^https?:/.test(checksums)) {
    const url = new URL(LICENCES, checksums);
    const response = await fetch(url);
    if (!response.ok) throw new Error(`cannot fetch ${url}: HTTP ${response.status}`);
    bytes = Buffer.from(await response.arrayBuffer());
  } else {
    bytes = readFileSync(path.join(path.dirname(checksums), LICENCES));
  }
  if (sha256(bytes) !== expected) throw new Error(`${LICENCES} is not the one the release's checksums list`);
  writeFileSync(path.join(packageDir, LICENCES), bytes);
  return { name: LICENCES, sha256: expected };
}

/** What is wrong with the copy in `packageDir`, about to be published. */
export function licenceProblems(packageDir, recorded) {
  const file = path.join(packageDir, LICENCES);
  if (!recorded?.sha256) return [`no record of the release's ${LICENCES}`];
  if (!existsSync(file)) return [`no ${LICENCES} in the package`];
  return sha256(readFileSync(file)) === recorded.sha256 ? [] : [`${LICENCES} is not the release's`];
}
