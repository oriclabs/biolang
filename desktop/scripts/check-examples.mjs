import { constants, access, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { execFile } from "node:child_process";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const desktopRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repositoryRoot = path.resolve(desktopRoot, "..");
const cli = process.env.BIOLANG_CLI
  ?? path.join(path.resolve(repositoryRoot, process.env.CARGO_TARGET_DIR ?? "target"), "debug", process.platform === "win32" ? "bl.exe" : "bl");
const helpPath = path.join(desktopRoot, "src", "generated", "help-index.json");
const metadataPath = path.join(desktopRoot, "src", "generated", "builtin-metadata.json");
const batchSize = 80;
const runtimeSmokePaths = [
  "examples/hello.bl",
  "examples/bio.bl",
  "examples/tables.bl",
  "examples/basics/collections.bl",
  "examples/basics/control_flow.bl",
  "examples/basics/error_handling.bl",
  "examples/basics/functions.bl",
  "examples/basics/pipes.bl",
  "examples/basics/strings.bl",
  "examples/data/datetime.bl",
  "examples/data/json_ops.bl",
  "examples/data/matrices.bl",
  "examples/data/regex.bl",
  "examples/data/sparse_matrix.bl",
  "examples/data/statistics.bl",
  "examples/data/tables.bl",
  "examples/data/text_ops.bl",
  "examples/pipelines/genomic_regions.bl",
  "examples/pipelines/qc_pipeline.bl",
  "examples/pipelines/sequence_analysis.bl",
  "examples/pipelines/variant_pipeline.bl",
];

await access(cli, constants.X_OK).catch(() => {
  throw new Error(
    `BioLang CLI not found at ${cli}. Build it with 'cargo build -p bl-cli' or set BIOLANG_CLI.`,
  );
});

// The start examples of the welcome screen, which run at one click.
const app = await readFile(path.join(desktopRoot, "src", "App.tsx"), "utf8");
const welcome = app.slice(app.indexOf("const welcomeExamples = ["), app.indexOf("] as const;", app.indexOf("const welcomeExamples = [")));
const welcomeExamples = [...welcome.matchAll(/fileName: "([^"]+)"[\s\S]*?source: `([^`]*)`/g)]
  .map(([, name, code]) => ({ name, code }));
if (!welcomeExamples.length) throw new Error("no welcome examples found in src/App.tsx");

const help = JSON.parse(await readFile(helpPath, "utf8"));
const snippets = [];
// A fragment is a book code block or a builtin's one-line example. Like a
// notebook cell it may use a name an earlier block defined, or stand for the
// reader's own data (`anova(groups)`), so an undefined name is not an error
// there; its syntax and argument counts are still checked. Example files are
// whole scripts and get every check.
const addSnippet = (entry, code, suffix, fragment) => {
  const normalized = code.trim();
  if (!normalized || normalized.includes("# biolang-check: skip")) return;
  snippets.push({
    label: `${entry.sourcePath ?? entry.id}${suffix}`,
    code: `${normalized}\n`,
    fragment,
  });
};

for (const entry of help.entries) {
  if (entry.kind === "example" && entry.code) {
    addSnippet(entry, entry.code, "", false);
    continue;
  }
  if (entry.kind === "builtin") {
    if (entry.example) addSnippet(entry, entry.example, ` (${entry.title} example)`, true);
    continue;
  }
  let block = 0;
  for (const match of entry.body.matchAll(/```(?:bio|biolang)[^\r\n]*\r?\n([\s\S]*?)```/g)) {
    block += 1;
    addSnippet(entry, match[1], ` (code block ${block})`, true);
  }
}

// `bl check` prints each error as a line naming the file, then
// "Kind: message" and its location. Warnings take one line and do not fail
// the check, so they are not findings here.
const parseFindings = (output) => {
  const findings = [];
  for (const line of output.split(/\r?\n/)) {
    const header = line.match(/(\d{5}\.bl):$/);
    if (header) {
      findings.push({ filename: header[1], lines: [] });
    } else if (findings.length) {
      findings[findings.length - 1].lines.push(line);
    }
  }
  return findings;
};
const undefinedName = /^NameError: '[^']*' is not defined/;

const generatedMetadata = JSON.parse(await readFile(metadataPath, "utf8"));
const { stdout: metadataOutput } = await execFileAsync(cli, ["metadata", "--format", "json"], {
  cwd: repositoryRoot,
  maxBuffer: 16 * 1024 * 1024,
});
const currentMetadata = JSON.parse(metadataOutput);
if (JSON.stringify(generatedMetadata) !== JSON.stringify(currentMetadata)) {
  throw new Error("Generated builtin metadata is stale. Run 'npm run generate:help' with the current BioLang CLI.");
}

const filter = process.env.BIOLANG_EXAMPLE_FILTER?.trim().toLowerCase();
const selectedSnippets = filter
  ? snippets.filter((snippet) => snippet.label.toLowerCase().includes(filter))
  : snippets;
if (!selectedSnippets.length) {
  throw new Error(`No inline BioLang examples matched '${process.env.BIOLANG_EXAMPLE_FILTER}'`);
}

const tempRoot = await mkdtemp(path.join(os.tmpdir(), "biolang-inline-examples-"));
const labels = new Map();
const fragments = new Set();
try {
  const paths = [];
  for (const [index, snippet] of selectedSnippets.entries()) {
    const filename = `${String(index + 1).padStart(5, "0")}.bl`;
    const absolute = path.join(tempRoot, filename);
    labels.set(filename, snippet.label);
    if (snippet.fragment) fragments.add(filename);
    await writeFile(absolute, snippet.code, "utf8");
    paths.push(absolute);
  }

  const errors = new Map();
  for (let offset = 0; offset < paths.length; offset += batchSize) {
    const batch = paths.slice(offset, offset + batchSize);
    try {
      await execFileAsync(cli, ["check", ...batch], {
        cwd: repositoryRoot,
        maxBuffer: 16 * 1024 * 1024,
      });
    } catch (error) {
      const rawMessage = String(error.stderr || error.stdout || error.message);
      const findings = parseFindings(rawMessage);
      if (!findings.length) {
        // Not a report about the files (a crash, a missing binary): fail the
        // batch rather than let it pass unseen.
        for (const file of batch) errors.set(labels.get(path.basename(file)), rawMessage.trim());
        continue;
      }
      for (const { filename, lines } of findings) {
        const kind = lines.find((line) => line.trim()) ?? "";
        if (fragments.has(filename) && undefinedName.test(kind)) continue;
        const label = labels.get(filename) ?? filename;
        const text = `${label}:\n${lines.join("\n").trim()}`;
        errors.set(label, errors.has(label) ? `${errors.get(label)}\n${text}` : text);
      }
    }
  }
  if (errors.size) {
    console.error(`${errors.size} inline BioLang examples failed syntax validation:`);
    for (const label of errors.keys()) console.error(`- ${label}`);
    if (process.env.BIOLANG_EXAMPLE_VERBOSE === "1") {
      console.error(`\n${[...new Set(errors.values())].join("\n\n")}`);
    }
    process.exitCode = 1;
  } else {
    const runtimeFailures = [];
    if (!filter) {
      const welcomePaths = [];
      for (const { name, code } of welcomeExamples) {
        const file = path.join(tempRoot, `welcome-${name}`);
        await writeFile(file, code);
        welcomePaths.push(file);
      }
      for (const relativePath of [...runtimeSmokePaths, ...welcomePaths]) {
        try {
          await execFileAsync(cli, ["run", relativePath], {
            cwd: repositoryRoot,
            env: { ...process.env, BIOLANG_NO_UPDATE_CHECK: "1" },
            maxBuffer: 16 * 1024 * 1024,
          });
        } catch (error) {
          runtimeFailures.push({
            relativePath,
            message: String(error.stderr || error.stdout || error.message).trim(),
          });
        }
      }
    }
    if (runtimeFailures.length) {
      console.error(`${runtimeFailures.length} BioLang runtime smoke examples failed:`);
      for (const failure of runtimeFailures) console.error(`- ${failure.relativePath}`);
      if (process.env.BIOLANG_EXAMPLE_VERBOSE === "1") {
        console.error(`\n${runtimeFailures.map((failure) => failure.message).join("\n\n")}`);
      }
      process.exitCode = 1;
    } else {
      const counts = selectedSnippets.reduce((result, snippet) => {
        const source = snippet.label.split(" (")[0];
        const kind = source.startsWith("examples/") ? "scripts"
          : source.includes("builtin-metadata") ? "builtins"
            : "documentation";
        result[kind] = (result[kind] ?? 0) + 1;
        return result;
      }, {});
      console.log(
        `Inline BioLang examples verified: ${selectedSnippets.length} total `
        + `(${counts.scripts ?? 0} scripts, ${counts.builtins ?? 0} builtins, `
        + `${counts.documentation ?? 0} documentation blocks); `
        + `${filter ? "runtime smoke skipped for filtered check" : `${runtimeSmokePaths.length + welcomeExamples.length} runtime smoke scripts passed`}`,
      );
    }
  }
} finally {
  await rm(tempRoot, { recursive: true, force: true });
}
