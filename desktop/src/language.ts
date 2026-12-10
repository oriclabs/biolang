import type { Monaco } from "@monaco-editor/react";
import { registerPipelineLens } from "./pipelineLens";
import { describeLiteral, literalAt } from "./sequence";

export const biolangKeywords = [
  "let",
  "const",
  "fn",
  "if",
  "else",
  "for",
  "in",
  "while",
  "break",
  "continue",
  "return",
  "match",
  "import",
  "as",
  "true",
  "false",
  "nil",
  "null",
  "and",
  "or",
  "not",
  "try",
  "catch",
  "pipeline",
  "stage",
  "assert",
  "yield",
  "enum",
  "struct",
  "trait",
  "impl",
];

export function registerBioLang(monaco: Monaco): void {
  if (monaco.languages.getLanguages().some((language) => language.id === "biolang")) return;

  monaco.languages.register({ id: "biolang", extensions: [".bl"], aliases: ["BioLang", "bl"] });
  monaco.languages.setLanguageConfiguration("biolang", {
    comments: { lineComment: "#" },
    brackets: [
      ["{", "}"],
      ["[", "]"],
      ["(", ")"],
    ],
    autoClosingPairs: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: '"', close: '"' },
    ],
    surroundingPairs: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: '"', close: '"' },
    ],
    indentationRules: {
      increaseIndentPattern: /\{[^}]*$/,
      decreaseIndentPattern: /^\s*\}/,
    },
  });

  monaco.languages.setMonarchTokensProvider("biolang", {
    keywords: biolangKeywords,
    typeKeywords: ["DNA", "RNA", "Protein", "Table", "List", "Record", "Interval", "Variant"],
    tokenizer: {
      root: [
        [/#.*$/, "comment"],
        [/\b(?:dna|rna|protein)"/, { token: "type.identifier", next: "@bioString" }],
        [/[a-zA-Z_][\w]*/, { cases: { "@keywords": "keyword", "@typeKeywords": "type", "@default": "identifier" } }],
        [/\d*\.\d+([eE][+-]?\d+)?/, "number.float"],
        [/0[xX][0-9a-fA-F]+/, "number.hex"],
        [/\d+/, "number"],
        [/"/, { token: "string.quote", next: "@string" }],
        [/[{}()[\]]/, "@brackets"],
        [/\|>|=>|->|==|!=|<=|>=|\+\+|\?\?|[+\-*\/%=<>!]/, "operator"],
        [/[,:;.]/, "delimiter"],
      ],
      string: [
        [/[^\\"]+/, "string"],
        [/\\./, "string.escape"],
        [/"/, { token: "string.quote", next: "@pop" }],
      ],
      bioString: [
        [/[ACGTUNRYSWKMBDHVacgtunryswkmbdhv-]+/, "string.bio"],
        [/"/, { token: "string.quote", next: "@pop" }],
      ],
    },
  });

  // Registered here rather than alongside the symbol providers because it is
  // pure text analysis: it needs no workspace, no language server, and no
  // package metadata, so it should work identically in Desktop and in the
  // browser build.
  monaco.languages.registerHoverProvider("biolang", {
    provideHover(model, position) {
      const line = model.getLineContent(position.lineNumber);
      const literal = literalAt(line, position.column);
      if (!literal) return null;
      return {
        range: new monaco.Range(
          position.lineNumber,
          literal.startColumn,
          position.lineNumber,
          literal.endColumn,
        ),
        contents: describeLiteral(literal).map((value) => ({ value })),
      };
    },
  });

  registerPipelineLens(monaco);

  monaco.editor.defineTheme("biolang-dark", {
    base: "vs-dark",
    inherit: true,
    rules: [
      { token: "comment", foreground: "94A0B2", fontStyle: "italic" },
      { token: "keyword", foreground: "B3A4F5" },
      { token: "type", foreground: "6FB0F5" },
      { token: "type.identifier", foreground: "6FB0F5", fontStyle: "bold" },
      { token: "string", foreground: "5FD08F" },
      { token: "string.bio", foreground: "5FD08F", fontStyle: "bold" },
      { token: "number", foreground: "F0B54A" },
      { token: "operator", foreground: "AAB4C3" },
    ],
    colors: {
      "editor.background": "#182031",
      "editor.foreground": "#e6eaf0",
      "editorLineNumber.foreground": "#94a0b2",
      "editorLineNumber.activeForeground": "#e6eaf0",
      "editorCursor.foreground": "#b3a4f5",
      "editor.selectionBackground": "#3b3470",
      "editor.inactiveSelectionBackground": "#2a2550",
      "editor.lineHighlightBackground": "#1d2638",
      "editorIndentGuide.background1": "#2c374c",
      "editorIndentGuide.activeBackground1": "#3e4b63",
      "editorBracketHighlight.foreground1": "#9fb4cc",
      "editorBracketHighlight.foreground2": "#b3a4f5",
      "editorBracketHighlight.foreground3": "#6fb0f5",
    },
  });
  monaco.editor.defineTheme("biolang-light", {
    base: "vs",
    inherit: true,
    rules: [
      { token: "comment", foreground: "5C6975", fontStyle: "italic" },
      { token: "keyword", foreground: "43308F" },
      { token: "type", foreground: "1D5FA8" },
      { token: "type.identifier", foreground: "1D5FA8", fontStyle: "bold" },
      { token: "string", foreground: "1A6B43" },
      { token: "string.bio", foreground: "1A6B43", fontStyle: "bold" },
      { token: "number", foreground: "8A5A00" },
      { token: "operator", foreground: "46535F" },
    ],
    colors: {
      "editor.background": "#ffffff",
      "editor.foreground": "#16202a",
      "editorLineNumber.foreground": "#5c6975",
      "editorLineNumber.activeForeground": "#16202a",
      "editorCursor.foreground": "#43308f",
      "editor.selectionBackground": "#d6cff2",
      "editor.inactiveSelectionBackground": "#e9e5f7",
      "editor.lineHighlightBackground": "#f3f5f4",
      "editorIndentGuide.background1": "#d9dfdc",
      "editorBracketHighlight.foreground1": "#43536b",
      "editorBracketHighlight.foreground2": "#43308f",
      "editorBracketHighlight.foreground3": "#1d5fa8",
      "editorIndentGuide.activeBackground1": "#b9c2be",
    },
  });
}

export function languageForPath(path: string): string {
  const extension = path.split(".").pop()?.toLowerCase();
  if (extension === "bl") return "biolang";
  if (extension === "toml") return "ini";
  if (extension === "md") return "markdown";
  if (extension === "json") return "json";
  if (extension === "csv" || extension === "tsv") return "plaintext";
  return "plaintext";
}
