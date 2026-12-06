# Using BioLang from an AI assistant (`bl mcp`)

`bl mcp` lets an AI assistant, such as Claude, Copilot or Cursor, run BioLang for
you: read your data, fit the model, draw the figure, and show you the code it ran.
It speaks the [Model Context Protocol](https://modelcontextprotocol.io) over stdio,
so any assistant that can start an MCP server can use it.

The answers come from BioLang, not from the model. An odds ratio or a p-value in
the reply is what BioLang computed, and the same code gives the same number when
you run it yourself.

## Set it up

Install `bl` first ([install.md](install.md)). Then add the server to your
assistant. If the assistant cannot find `bl`, which can happen with desktop apps
that do not read your shell's `PATH`, give the full path to the executable
instead of `bl`.

### Claude Code

From the folder that holds your data:

```bash
claude mcp add biolang -- bl mcp
```

Add `--scope project` to write the setting to `.mcp.json`, so everyone who
opens the project gets it.

### Claude Desktop

Settings, then Developer, then Edit Config, and add to `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "biolang": {
      "command": "bl",
      "args": ["mcp", "--root", "/Users/you/projects/outbreak"]
    }
  }
}
```

Claude Desktop does not start the server in a folder you choose, so `--root`
names the folder your data is in. On Windows write the path with forward
slashes, for example `C:/Users/you/projects/outbreak`.

### VS Code (Copilot agent mode)

In `.vscode/mcp.json` in your project:

```json
{
  "servers": {
    "biolang": {
      "type": "stdio",
      "command": "bl",
      "args": ["mcp", "--root", "${workspaceFolder}"]
    }
  }
}
```

### Cursor and other assistants

Cursor reads `.cursor/mcp.json`, with the same `mcpServers` entry as Claude
Desktop above. Any other assistant that runs a stdio MCP server needs the
command `bl` and the arguments `mcp --root <your data folder>`.

## What it can do

| Tool | What it does |
|---|---|
| `eval` | Run BioLang code. Variables persist between calls, as in a REPL. |
| `run_file` | Run a `.bl` script. Its imports resolve beside it. |
| `builtin_help` | The exact signature, parameters and example of a function. |
| `list_builtins` | Find functions by what they do, such as "odds ratio" or "epidemic curve". |
| `inspect_table` | The columns, types and first rows of a table in the session. |
| `codebook` | Variable labels, value labels and missing codes of a table. |
| `list_variables` | What the session holds. |
| `reset_session` | Start a fresh session. |

Values come back with their structure: a table as columns and its first rows, a
record as its fields. A plot comes back as an image the assistant can look at.

Assistants guess function names for a language they have not seen much. If the
code it writes fails with an unknown function, ask it to look the function up
with `builtin_help` or `list_builtins` first.

## What the assistant's code may do

The assistant decides what code to run, so by default that code is confined, as
a script fetched from the web is under `bl run <url>`:

| | |
|---|---|
| Allowed | Reading and writing files in the root folder, and fetching from the web |
| Not allowed | Starting programs (`shell`, `py`, `r`, containers), reading environment variables, uploading or posting data, and any file outside the root folder |

When the assistant needs more, its code fails with a message naming the
permission, and you decide:

```bash
bl mcp --allow subprocess                    # let it run shell() and other programs
bl mcp --allow env                           # let it read environment variables
bl mcp --allow-host rest.ensembl.org         # fetch from these hosts only
bl mcp --trust                               # your full permissions, as `bl run` of a local file
```

The permissions are `subprocess`, `env`, `net-read`, `net-write`, `fs-read`,
`fs-write` and `plugin`. Give `--allow` once per permission, or a
comma-separated list.

This stops accidents and careless requests. It is not isolation: the server
runs as you. Even a plain web request can carry data in its address, so for
data that must not leave the machine, name the only hosts it may reach with
`--allow-host`.
