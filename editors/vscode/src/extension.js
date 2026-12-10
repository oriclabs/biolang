// BioLang for VS Code.
//
// Highlighting comes from the TextMate grammar and works on its own. The
// rest - completion, hover, diagnostics, go to definition, rename, formatting
// - comes from the BioLang language server, `bl lsp`, so it always matches the
// installed BioLang rather than a copy of its builtin list kept here.

"use strict";

const { spawn } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;
let output;
let selectionRun = 0;
// Each run's result, for the integration test: terminal -> Promise<{ code, output }>.
const runs = new WeakMap();

function config() {
  return vscode.workspace.getConfiguration("biolang");
}

function blPath() {
  return config().get("path") || "bl";
}

// Where a run starts: the file's folder (the default, so relative paths like
// data/reads.fq resolve as with `bl run` there) or its workspace folder.
function workingDirectory(uri) {
  if (config().get("run.workingDirectory") === "workspace") {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (folder) return folder.uri.fsPath;
  }
  return path.dirname(uri.fsPath);
}

async function startServer() {
  if (!config().get("languageServer.enabled")) return;
  const command = blPath();
  // No transport: stdio is the default for an executable, and naming it makes
  // the client append --stdio, which `bl lsp` does not accept.
  const serverOptions = { command, args: ["lsp"] };
  const clientOptions = {
    documentSelector: [
      { scheme: "file", language: "biolang" },
      { scheme: "untitled", language: "biolang" },
    ],
    outputChannel: output,
  };
  const starting = new LanguageClient("biolang", "BioLang Language Server", serverOptions, clientOptions);
  try {
    await starting.start();
    client = starting;
  } catch (error) {
    output.appendLine(String(error && error.stack ? error.stack : error));
    starting.dispose().catch(() => {});
    // Not awaited: the restart that a new biolang.path triggers must not wait
    // for someone to answer this.
    vscode.window.showWarningMessage(
      `BioLang: could not start "${command} lsp", so there is highlighting but no completion or diagnostics. `
        + "Install BioLang, or set biolang.path to the bl executable. "
        + "`bl lsp` runs the bl-lsp program beside bl, which releases include.",
      "Install BioLang",
      "Set Path",
    ).then((choice) => {
      if (choice === "Install BioLang") {
        vscode.env.openExternal(vscode.Uri.parse("https://biolang.dev/docs/getting-started/installation"));
      } else if (choice === "Set Path") {
        vscode.commands.executeCommand("workbench.action.openSettings", "biolang.path");
      }
    });
  }
}

async function stopServer() {
  if (!client) return;
  const stopping = client;
  client = undefined;
  try {
    await stopping.stop();
  } catch (error) {
    output.appendLine(String(error));
  }
}

// Runs bl directly as the terminal's process, so no shell has to quote the
// paths (cmd, PowerShell and bash each quote differently).
// Runs `bl run <file>` in a terminal the extension drives. bl is started
// directly, so no shell has to quote the path, and the terminal stays open
// after the run with its output and exit code. A terminal whose own process is
// bl would close, output and all, as soon as the script finished.
function runInTerminal(name, file, cwd, onExit) {
  const write = new vscode.EventEmitter();
  const close = new vscode.EventEmitter();
  const command = blPath();
  let child;
  let finish;
  let text = "";
  const done = new Promise((resolve) => { finish = resolve; });
  const show = (chunk) => {
    const s = String(chunk);
    text += s;
    write.fire(s.replace(/\r?\n/g, "\r\n"));
  };
  const pty = {
    onDidWrite: write.event,
    onDidClose: close.event,
    open() {
      child = spawn(command, ["run", file], { cwd, env: process.env });
      child.stdout.on("data", show);
      child.stderr.on("data", show);
      child.on("error", (error) => {
        show(`Could not start ${command}: ${error.message}\nInstall BioLang, or set biolang.path to the bl executable.\n`);
        if (onExit) onExit();
        finish({ code: -1, output: text });
      });
      child.on("close", (code, signal) => {
        write.fire(`\r\n\x1b[2m${signal ? `stopped (${signal})` : `bl exited with code ${code}`}\x1b[0m\r\n`);
        if (onExit) onExit();
        finish({ code: code === null ? -1 : code, output: text });
      });
    },
    close() {
      if (child && child.exitCode === null) child.kill();
    },
    handleInput(data) {
      if (!child || child.exitCode !== null) return;
      if (data === "\x03") {
        child.kill();
        return;
      }
      // Echo what is typed, as a terminal would, and pass it to the script.
      const line = data.replace(/\r/g, "\n");
      write.fire(line.replace(/\n/g, "\r\n"));
      child.stdin.write(line);
    },
  };
  const terminal = vscode.window.createTerminal({ name, pty });
  runs.set(terminal, done);
  terminal.show(true);
  return terminal;
}

async function runFile() {
  const editor = vscode.window.activeTextEditor;
  if (!editor || editor.document.languageId !== "biolang") return;
  const document = editor.document;
  if (document.isUntitled) {
    // Nowhere for relative paths to start from; run it like a selection.
    return runSelection(true);
  }
  if (document.isDirty) await document.save();
  return runInTerminal(`BioLang: ${path.basename(document.fileName)}`, document.fileName, workingDirectory(document.uri));
}

async function runSelection(wholeDocument) {
  const editor = vscode.window.activeTextEditor;
  if (!editor || editor.document.languageId !== "biolang") return;
  const document = editor.document;
  const text = wholeDocument === true || editor.selection.isEmpty
    ? document.getText()
    : editor.selections.map((selection) => document.getText(selection)).join("\n");
  selectionRun += 1;
  const file = path.join(os.tmpdir(), `biolang-selection-${process.pid}-${selectionRun}.bl`);
  fs.writeFileSync(file, text, "utf8");
  const cwd = document.isUntitled
    ? (vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders[0].uri.fsPath) || os.homedir()
    : workingDirectory(document.uri);
  // The file is only needed while bl runs it.
  return runInTerminal("BioLang: selection", file, cwd, () => fs.rm(file, { force: true }, () => {}));
}

// Starts and stops one at a time: a restart asked for while the server is
// still starting waits for that start instead of stopping a half-started
// client.
let lifecycle = Promise.resolve();
function restartServer() {
  lifecycle = lifecycle.then(stopServer).then(startServer).catch((error) => output.appendLine(String(error)));
  return lifecycle;
}

async function activate(context) {
  output = vscode.window.createOutputChannel("BioLang");
  context.subscriptions.push(
    output,
    vscode.commands.registerCommand("biolang.runFile", runFile),
    vscode.commands.registerCommand("biolang.runSelection", () => runSelection(false)),
    vscode.commands.registerCommand("biolang.restartServer", restartServer),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("biolang.path") || event.affectsConfiguration("biolang.languageServer.enabled")) {
        return restartServer();
      }
    }),
  );
  await restartServer();
  // Exposed for the integration test; not an API.
  return { client: () => client, run: (terminal) => runs.get(terminal) };
}

function deactivate() {
  return lifecycle.then(stopServer);
}

module.exports = { activate, deactivate };
