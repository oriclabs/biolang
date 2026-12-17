import type {
  CodeImportResult,
  JobTraceEntry,
  PreviewMetrics,
  ConsoleEnvironment,
  ConsoleResponse,
  ImportValidationReport,
  StructuredResult,
} from "./types";

interface WasmEvaluation {
  ok: boolean;
  value?: string;
  type?: string;
  output?: string;
  error?: string;
  structured?: StructuredResult;
  // Typed results promoted from print/println, in display order, with the
  // program's own return value appended when it is structured.
  results?: StructuredResult[];
  // Printed values tagged with the line that printed them, for the inline
  // annotations the editor draws after a run.
  trace?: JobTraceEntry[];
}

interface WasmVariable {
  name: string;
  type?: string;
  typeName?: string;
  preview: string;
  sizeBytes?: number;
  members?: string[];
}

/**
 * BioLang in the browser Workbench is the npm package's worker
 * (`biolang/worker`), the same one pages use: the page stays responsive
 * while a script runs, Stop ends it at once, a memory limit keeps it from
 * taking the tab down, and large files are read a piece at a time. The
 * worker's files are copied beside the module (scripts/copy-npm-runtime.mjs),
 * and it loads the module the Workbench already serves.
 */
interface BioLangWorker {
  run(source: string): Promise<WasmEvaluation>;
  reset(): Promise<void>;
  variables(): Promise<WasmVariable[]>;
  formatSource(source: string, indent: number): Promise<string>;
  qcMetrics(kind: string, text: string): Promise<PreviewMetrics | null>;
  import(source: string, format: string, filename: string): Promise<ImportEnvelope>;
  validateImport(source: string, options: { notebook: boolean }): Promise<ImportValidationReport>;
  mountFile(path: string, file: Blob): Promise<void>;
  unmountFile(path: string): Promise<void>;
  cancel(): Promise<void>;
}

interface WorkerModule {
  BioLangWorker: { create(options: Record<string, unknown>): Promise<BioLangWorker> };
}

interface ImportEnvelope {
  ok: boolean;
  result?: CodeImportResult;
  error?: string;
}

let runtimePromise: Promise<BioLangWorker> | undefined;
let workspace: Record<string, string> = {};
let binaries: Record<string, Blob> = {};
// Each workspace file as the worker last received it: text, or the File.
// WRITTEN marks a file the worker wrote itself and the workspace has not
// taken in yet (see browserFileKept).
const WRITTEN = Symbol("written by the worker");
const sent = new Map<string, string | Blob | typeof WRITTEN>();
let consoleResponseId = 0;
let fileWritten: ((path: string, blob: Blob) => void) | undefined;
let writesKept: () => Promise<void> = () => Promise.resolve();

/**
 * A path as the workspace keeps it: forward slashes, no leading "./" or "/".
 * Undefined for one that leaves the workspace ("..").
 */
export function workspacePath(path: string): string | undefined {
  const normalized = path.replaceAll("\\", "/").replace(/^(\.\/)+/, "").replace(/^\/+/, "");
  if (!normalized || normalized.split("/").includes("..")) return undefined;
  return normalized;
}

/**
 * Called with each file a BioLang script writes, to keep it in the
 * workspace; `kept` resolves once every write reported so far is in it, and
 * the worker is not brought in step with the workspace before then.
 */
export function onBrowserFileWritten(callback: (path: string, blob: Blob) => void, kept: () => Promise<void>) {
  fileWritten = callback;
  writesKept = kept;
}

/**
 * The workspace now holds `content` at `path`, the file the worker wrote:
 * the worker has it already, so it is not sent back.
 */
export function browserFileKept(path: string, content: string | Blob) {
  if (sent.get(path) === WRITTEN) sent.set(path, content);
}

/**
 * The workspace's text files and binary files (BAM, CRAM, gzip, indexes),
 * which the worker is kept in step with before each call.
 */
export function setBrowserRuntimeWorkspace(files: Record<string, string>, blobs: Record<string, Blob> = {}) {
  workspace = files;
  binaries = blobs;
}

async function runtime(): Promise<BioLangWorker> {
  runtimePromise ??= (async () => {
    const base = new URL("./wasm/", document.baseURI);
    const module = await import(/* @vite-ignore */ new URL("npm/worker.js", base).href) as WorkerModule;
    return module.BioLangWorker.create({
      wasmUrl: new URL("bl_wasm.js", base).href,
      workerUrl: new URL("npm/worker-runtime.js", base).href,
      onOutput: () => {},
      onFile: (path: string, blob: Blob) => {
        // The worker holds the file already. Until the workspace has taken
        // it in, it is WRITTEN: kept, it is not sent back; refused, it is
        // removed from the worker at the next call.
        sent.set(workspacePath(path) ?? path, WRITTEN);
        fileWritten?.(path, blob);
      },
    });
  })().catch((error) => {
    runtimePromise = undefined;
    throw error;
  });
  return runtimePromise;
}

/** The worker, with every workspace file that changed since the last call handed over. */
async function synced(): Promise<BioLangWorker> {
  const bl = await runtime();
  // A file still being taken into the workspace would look deleted.
  await writesKept();
  for (const [path, content] of Object.entries(workspace)) {
    if (sent.get(path) === content) continue;
    await bl.mountFile(path, new Blob([content]));
    sent.set(path, content);
  }
  for (const [path, blob] of Object.entries(binaries)) {
    if (sent.get(path) === blob) continue;
    await bl.mountFile(path, blob);
    sent.set(path, blob);
  }
  for (const path of [...sent.keys()]) {
    if (path in workspace || path in binaries) continue;
    await bl.unmountFile(path);
    sent.delete(path);
  }
  return bl;
}

/** Stops what is running at once. Files stay; variables do not. */
export async function stopBrowserRuntime(): Promise<void> {
  if (!runtimePromise) return;
  await (await runtimePromise).cancel();
}

export async function evaluateBrowserSource(
  source: string,
  reset = false,
): Promise<WasmEvaluation> {
  const bl = await synced();
  if (reset) await bl.reset();
  return bl.run(source);
}

/** Canonical layout for a document, from the same formatter `bl fmt` runs. */
export async function formatBrowserSource(source: string, indent: number): Promise<string> {
  return (await runtime()).formatSource(source, indent);
}

/** Sequencing quality metrics, from the same `bl-qc` the Desktop build uses. */
export async function browserQcMetrics(
  kind: string,
  text: string,
): Promise<PreviewMetrics | undefined> {
  return (await (await runtime()).qcMetrics(kind, text)) ?? undefined;
}

export async function importBrowserSource(
  source: string,
  format: string,
  filename: string,
): Promise<CodeImportResult> {
  const envelope = await (await runtime()).import(source, format, filename);
  if (!envelope.ok || !envelope.result) {
    throw new Error(envelope.error || `Cannot import ${filename}`);
  }
  return envelope.result;
}

export async function validateBrowserImport(
  content: string,
  notebook: boolean,
): Promise<ImportValidationReport> {
  return (await runtime()).validateImport(content, { notebook });
}

function consoleEnvironment(variables: WasmVariable[]): ConsoleEnvironment {
  const mapped = variables.map((variable) => ({
    name: variable.name,
    typeName: variable.typeName ?? variable.type ?? "Value",
    preview: variable.preview,
    sizeBytes: variable.sizeBytes ?? new TextEncoder().encode(variable.preview).byteLength,
    members: variable.members ?? [],
  }));
  return {
    variables: mapped,
    totalBytes: mapped.reduce((total, variable) => total + variable.sizeBytes, 0),
  };
}

async function inspectEnvironment(bl: BioLangWorker): Promise<ConsoleEnvironment> {
  return consoleEnvironment(await bl.variables());
}

export async function browserConsoleResponse(source?: string): Promise<ConsoleResponse> {
  const bl = await synced();
  const startedAt = performance.now();
  let evaluation: WasmEvaluation | undefined;
  if (source?.trim()) {
    evaluation = await bl.run(source);
  }
  const hasValue = evaluation?.value
    && !["null", "nil", "Nil", "()", "None"].includes(evaluation.value);
  return {
    protocol: "biolang.console/v1",
    id: ++consoleResponseId,
    status: evaluation && !evaluation.ok ? "error" : "ok",
    output: evaluation?.output ?? "",
    value: evaluation?.ok && hasValue
      ? {
          kind: "text",
          typeName: evaluation.type ?? "Value",
          text: evaluation.value!,
          columns: [],
          rows: [],
          truncated: false,
        }
      : undefined,
    error: evaluation?.ok === false ? evaluation.error ?? "BioLang evaluation failed" : undefined,
    durationMs: Math.max(0, performance.now() - startedAt),
    environment: await inspectEnvironment(bl),
  };
}

/**
 * Clears the console's variables. Before BioLang has started there are none,
 * and starting the worker only to clear it would hold up opening a workspace.
 */
export async function closeBrowserConsole(): Promise<void> {
  if (!runtimePromise) return;
  await (await runtimePromise).reset();
}

export async function resetBrowserConsole(): Promise<ConsoleResponse> {
  await (await runtime()).reset();
  return browserConsoleResponse();
}
