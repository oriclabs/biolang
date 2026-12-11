# Setting up `bl mcp`

`bl mcp` is a Model Context Protocol server over stdio that lets an assistant run BioLang:
`eval` code in a persistent session, run `.bl` files, and look builtins up. The numbers in
the answer are then BioLang's, not the model's. From the BioLang docs (docs/mcp.md in the
repository, biolang.dev/docs/tools/mcp.html).

Install `bl` first. If the assistant cannot find `bl` (desktop apps often do not read the
shell's `PATH`), give the full path to the executable instead of `bl`.

## Claude Code

From the folder that holds the data:

```bash
claude mcp add biolang -- bl mcp
```

Add `--scope project` to write the setting to `.mcp.json`, so everyone who opens the
project gets it.

## Claude Desktop

Settings, then Developer, then Edit Config; add to `claude_desktop_config.json`:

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

Claude Desktop does not start the server in a folder you choose, so `--root` names the
data folder. On Windows write the path with forward slashes: `C:/Users/you/projects/outbreak`.

## VS Code (Copilot agent mode)

`.vscode/mcp.json` in the project:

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

## Cursor and others

Cursor reads `.cursor/mcp.json`, with the same `mcpServers` entry as Claude Desktop. Any
other assistant that runs a stdio MCP server needs the command `bl` and the arguments
`mcp --root <data folder>`.

## The tools

| Tool | Arguments | What it does |
|---|---|---|
| `eval` | `code` | Run BioLang code. Variables persist between calls, as in a REPL. |
| `run_file` | `path` | Run a `.bl` script; its imports resolve beside it. |
| `builtin_help` | `name` | The exact signature, parameters, summary and example of a builtin; a wrong name returns the nearest names. |
| `list_builtins` | `filter`, `limit` | Find builtins by what they do: every word of `filter` must appear in the name, signature, category or summary. |
| `inspect_table` | `var`, `limit` | Columns, types and first rows of a table in the session. |
| `codebook` | `var` | Variable labels, value labels and missing codes of a table. |
| `list_variables` | | What the session holds. |
| `reset_session` | | Start a fresh session. |

Values come back with their structure (a table as columns and first rows, a record as
fields), and a plot comes back as an image.

## What the code may do

By default the code an assistant runs is confined, as a script fetched from the web is
under `bl run <url>`:

| | |
|---|---|
| Allowed | Reading and writing files in the root folder, and fetching from the web |
| Not allowed | Starting programs (`shell`, `py`, `r`, containers), reading environment variables, uploading or posting data, and any file outside the root folder |

Code that needs more fails with a message naming the permission. The user decides:

```bash
bl mcp --allow subprocess                    # let it run shell() and other programs
bl mcp --allow env                           # let it read environment variables
bl mcp --allow-host rest.ensembl.org         # fetch from these hosts only
bl mcp --trust                               # full permissions, as `bl run` of a local file
```

The permissions are `subprocess`, `env`, `net-read`, `net-write`, `fs-read`, `fs-write`
and `plugin`; give `--allow` once per permission or as a comma-separated list. This stops
accidents, not a determined attacker: the server runs as the user. For data that must not
leave the machine, name the only hosts it may reach with `--allow-host`.

When an `eval` fails because of a permission, tell the user which flag would allow it;
do not try to work around the restriction.
