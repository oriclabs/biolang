# BioLang for VS Code

Support for [BioLang](https://biolang.dev) in VS Code, and in editors built on
it such as Cursor and Positron.

- **Highlighting** for `.bl` files, including sequence literals (`dna"ATGC"`),
  f-strings, regex literals and pipes, and for ` ```biolang ` blocks in Markdown.
- **The BioLang language server** (`bl lsp`):
  - completion, hover documentation and signature help for every builtin;
  - diagnostics as you type;
  - go to definition, find references and rename;
  - document symbols, formatting and quick fixes.
- **Run File** and **Run Selection**: the play button in the editor title bar,
  the editor's context menu, or <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd>
  (<kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> on macOS). Each runs
  `bl run` in a terminal, started in the file's folder so relative paths like
  `data/reads.fq` resolve as they do on the command line. The terminal keeps
  the output and exit code after the run; <kbd>Ctrl</kbd>+<kbd>C</kbd> stops a run.

## Requirements

BioLang itself: see [installation](https://biolang.dev/docs/getting-started/installation).
The extension starts `bl` from your `PATH`; if it is somewhere else, set
**BioLang: Path** (`biolang.path`) to the executable. Without it, you still get
highlighting, and the extension tells you what is missing.

The language server comes with `bl`, so completion and diagnostics always
match the BioLang you have installed. `bl lsp` starts the `bl-lsp` program that
sits beside `bl` in every release. If you built BioLang yourself, build that
too (`cargo build -p bl-lsp`).

## Settings

| Setting | Default | |
|---|---|---|
| `biolang.path` | `bl` | The `bl` executable. |
| `biolang.languageServer.enabled` | `true` | Run `bl lsp`. |
| `biolang.run.workingDirectory` | `file` | Start runs in the file's folder, or `workspace` for its workspace folder. |

## Development

```bash
cd editors/vscode
npm install
npm test                      # the grammar, through VS Code's TextMate engine
BIOLANG_CLI=/path/to/bl VSCODE_PATH=/path/to/Code npm run test:vscode
                              # the extension in a real VS Code: server, completion, hover, run
npm run package               # biolang.vsix
```

`npm test` also checks that every keyword the lexer
(`crates/bl-lexer/src/token.rs`) knows is highlighted, so a new keyword cannot be
added without the grammar.
