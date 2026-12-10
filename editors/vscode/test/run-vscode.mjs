// Runs test/suite in a real VS Code with this extension loaded, in a
// throwaway profile. Uses the installed VS Code when VSCODE_PATH points at its
// executable (Code.exe), and otherwise downloads one into .vscode-test.
// BIOLANG_CLI points at the bl to use for the language server and runs.
import path from "node:path";
import { mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import { fileURLToPath } from "node:url";
import { runTests } from "@vscode/test-electron";

const here = path.dirname(fileURLToPath(import.meta.url));
const extensionDevelopmentPath = path.resolve(here, "..");
const extensionTestsPath = path.join(here, "suite", "index.js");
const profile = mkdtempSync(path.join(os.tmpdir(), "biolang-vscode-"));
try {
  await runTests({
    vscodeExecutablePath: process.env.VSCODE_PATH || undefined,
    extensionDevelopmentPath,
    extensionTestsPath,
    launchArgs: [
      path.join(here, "fixture"),
      "--disable-extensions",
      "--skip-welcome",
      "--skip-release-notes",
      `--user-data-dir=${path.join(profile, "data")}`,
      `--extensions-dir=${path.join(profile, "extensions")}`,
    ],
    extensionTestsEnv: { BIOLANG_CLI: process.env.BIOLANG_CLI || "bl" },
  });
} finally {
  rmSync(profile, { recursive: true, force: true });
}
