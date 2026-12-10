// Runs inside VS Code (see run-vscode.mjs).
"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");

const fixture = path.resolve(__dirname, "..", "fixture");

async function until(what, check, timeout = 30000) {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await check();
    if (value) return value;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
}

async function open(name) {
  const document = await vscode.workspace.openTextDocument(path.join(fixture, name));
  await vscode.window.showTextDocument(document);
  return document;
}

const checks = [
  ["a .bl file is BioLang", async () => {
    const document = await open("example.bl");
    assert.strictEqual(document.languageId, "biolang");
  }],
  ["the language server starts", async () => {
    console.log(`using bl at ${process.env.BIOLANG_CLI}`);
    await vscode.workspace.getConfiguration("biolang").update("path", process.env.BIOLANG_CLI, vscode.ConfigurationTarget.Global);
    const extension = vscode.extensions.getExtension("oriclabs.biolang");
    const api = await extension.activate();
    await until("the language server", () => api.client() && api.client().isRunning());
  }],
  ["diagnostics name an undefined function", async () => {
    const document = await open("broken.bl");
    const diagnostics = await until("diagnostics", () => {
      const found = vscode.languages.getDiagnostics(document.uri);
      return found.length ? found : null;
    });
    assert.ok(diagnostics.some((d) => /no_such_function/.test(d.message)), diagnostics.map((d) => d.message).join("; "));
  }],
  ["completion offers builtins", async () => {
    const document = await open("example.bl");
    const position = new vscode.Position(2, 30); // inside gc_content
    let labels = [];
    // VS Code's own word suggestions can arrive before the server's.
    await until("gc_content among the completions", async () => {
      const result = await vscode.commands.executeCommand("vscode.executeCompletionItemProvider", document.uri, position);
      labels = result ? result.items.map((item) => (typeof item.label === "string" ? item.label : item.label.label)) : [];
      return labels.includes("gc_content");
    }).catch((error) => { throw new Error(`${error.message}; got ${labels.slice(0, 20).join(", ")}`); });
  }],
  ["hover documents a builtin", async () => {
    const document = await open("example.bl");
    const line = document.lineAt(2).text;
    const position = new vscode.Position(2, line.indexOf("gc_content") + 3);
    const hovers = await until("hover", async () => {
      const result = await vscode.commands.executeCommand("vscode.executeHoverProvider", document.uri, position);
      return result && result.length ? result : null;
    });
    const text = hovers.map((h) => h.contents.map((c) => (typeof c === "string" ? c : c.value)).join("\n")).join("\n");
    assert.match(text, /gc_content/);
  }],
  ["Run File runs bl in a terminal and keeps its output", async () => {
    await open("example.bl");
    const terminal = await vscode.commands.executeCommand("biolang.runFile");
    assert.ok(terminal, "no terminal");
    const api = vscode.extensions.getExtension("oriclabs.biolang").exports;
    const result = await api.run(terminal);
    assert.strictEqual(result.code, 0, result.output);
    assert.match(result.output, /mean GC 0\.444/);
    assert.strictEqual(terminal.exitStatus, undefined, "the terminal closed, taking the output with it");
  }],
  ["Run Selection runs only the selection", async () => {
    const document = await open("example.bl");
    const editor = vscode.window.activeTextEditor;
    editor.selection = new vscode.Selection(new vscode.Position(1, 0), new vscode.Position(2, 0));
    const terminal = await vscode.commands.executeCommand("biolang.runSelection");
    const result = await vscode.extensions.getExtension("oriclabs.biolang").exports.run(terminal);
    assert.strictEqual(result.code, 0, result.output);
    assert.doesNotMatch(result.output, /mean GC/);
    assert.strictEqual(document.isDirty, false);
  }],
];

async function run() {
  const failures = [];
  for (const [name, check] of checks) {
    try {
      await check();
      console.log(`ok - ${name}`);
    } catch (error) {
      console.log(`not ok - ${name}: ${error.message}`);
      failures.push(name);
    }
  }
  if (failures.length) throw new Error(`${failures.length} check(s) failed: ${failures.join(", ")}`);
}

module.exports = { run };
