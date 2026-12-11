import type { BioLangSession } from "./session.js";

/**
 * A JSON Schema object describing a tool's arguments.
 */
export interface ToolInputSchema {
  /** Always `"object"`: a tool takes one JSON object of named arguments. */
  type: "object";
  /** Each argument's name, with its JSON type and a description. */
  properties: Record<string, { type: string; description: string }>;
  /** The arguments a call must give. Absent when every argument is optional. */
  required?: string[];
}

/**
 * One tool, in the shape the Anthropic Messages API takes as a tool. MCP
 * calls the schema `inputSchema`; `serve()` renames it.
 */
export interface ToolDefinition {
  /** The tool's name, as `bl mcp` names it: `eval`, `run_file`, `codebook`, ... */
  name: string;
  /** What the tool does, word for word as `bl mcp` describes it. */
  description: string;
  /** The tool's arguments, as `bl mcp` declares them. */
  input_schema: ToolInputSchema;
}

/**
 * The eight tools of `bl mcp`: eval, run_file, codebook, inspect_table,
 * list_variables, list_builtins, builtin_help and reset_session, with the
 * descriptions and argument schemas `bl mcp` gives them. Frozen.
 */
export declare const TOOL_DEFINITIONS: readonly Readonly<ToolDefinition>[];

/**
 * The answer `reset_session` gives, as an error, unless the tools were made
 * with `allowReset: true`.
 */
export declare const RESET_REFUSED: string;

/** An MCP content block of a tool result. */
export type ToolContent =
  | {
      /** A block of text. */
      type: "text";
      /** The text. */
      text: string;
    }
  | {
      /** A picture. */
      type: "image";
      /** The picture's bytes, base64-encoded. */
      data: string;
      /** The picture's format: always `"image/png"`. */
      mimeType: "image/png";
    };

/** What one tool call returned. Frozen. */
export declare class ToolResult {
  /**
   * Makes a result. The tools make these; you rarely need to.
   * @param text The answer.
   * @param isError Whether the call failed.
   * @param images PNG pictures, base64-encoded.
   */
  constructor(text: string, isError?: boolean, images?: readonly string[]);
  /**
   * The tool's answer: usually pretty-printed JSON, the text `bl mcp` sends
   * for the same call.
   */
  readonly text: string;
  /** True when the call failed: bad arguments, a BioLang error, an unknown tool. */
  readonly isError: boolean;
  /**
   * PNG pictures, base64-encoded. Empty here: the WebAssembly engine cannot
   * render a plot to PNG, so a plot is described in `text` instead.
   */
  readonly images: readonly string[];
  /** The result as MCP content blocks: the text, then each picture. */
  content(): ToolContent[];
  /** The text. */
  toString(): string;
}

/** Options for `tools()` and `serve()`. */
export interface ToolsOptions {
  /**
   * Let `reset_session` clear the session (`session.reset()`), as `bl mcp`
   * does. Off by default: the session is the program's, and resetting it
   * would drop the variables the program set.
   */
  allowReset?: boolean;
  /**
   * The folder `run_file` paths are relative to. Defaults to the process's
   * current directory. Files are read only under Node.
   */
  cwd?: string;
}

/** Options for `serve()`. */
export interface ServeOptions extends ToolsOptions {
  /** The server name the MCP client sees. Defaults to `"biolang"`. */
  name?: string;
  /**
   * The MCP transport to serve on, such as the SDK's `InMemoryTransport` in
   * a test. Defaults to a `StdioServerTransport` on stdin and stdout.
   */
  transport?: unknown;
}

/** The `bl mcp` tools over one BioLang session. Made by `tools()`. */
export declare class BioLangTools {
  /**
   * Makes the tools for `session`. Same as `tools(session, options)`.
   * @param session The session the tools run in.
   * @param options Whether `reset_session` may reset it, and where files are read from.
   */
  constructor(session: BioLangSession, options?: ToolsOptions);
  /** The session the tools run in. */
  readonly session: BioLangSession;
  /** A fresh copy of the tool definitions, to hand to a model API. */
  readonly definitions: ToolDefinition[];
  /**
   * Runs the tool `name` with `args`, the JSON object the model sent.
   * Never rejects for a failed call: the failure comes back with `isError`
   * set. BioLang's printing goes into the result, not to stdout.
   * @param name The tool's name.
   * @param args The tool's arguments.
   */
  call(name: string, args?: Record<string, unknown>): Promise<ToolResult>;
}

/**
 * The tools of `bl mcp` over a session you already have, so an assistant
 * sees the variables your program set:
 *
 * ```js
 * const kit = tools(session);
 * kit.definitions;                                  // [{ name, description, input_schema }, ...]
 * const result = await kit.call("eval", { code: "nrow(samples)" });
 * result.text;                                      // the JSON text bl mcp would send
 * ```
 *
 * `reset_session` is refused unless `allowReset` is set. The code runs with
 * your program's permissions; `bl mcp`'s limits do not apply.
 * @param session The session the tools run in.
 * @param options Whether `reset_session` may reset it, and where files are read from.
 */
export declare function tools(session: BioLangSession, options?: ToolsOptions): BioLangTools;

/**
 * Runs an MCP server offering the `bl mcp` tools over `session`, on stdin
 * and stdout unless `options.transport` names another transport. Resolves
 * once the server is connected, to the SDK's `Server`; call its `close()` to
 * stop.
 *
 * Needs the optional peer dependency `@modelcontextprotocol/sdk`
 * (`npm install @modelcontextprotocol/sdk`); without it the promise rejects
 * with an error that says so. On stdio, nothing else in the program may
 * write to stdout.
 * @param session The session the tools run in.
 * @param options The server name, the transport, and the tool options.
 */
export declare function serve(session: BioLangSession, options?: ServeOptions): Promise<unknown>;
