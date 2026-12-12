"""Give an AI assistant the BioLang session your Python program is using.

``bl mcp`` starts a BioLang session of its own. This module offers the same
tools over a session you already have, so the assistant sees the variables
your program set::

    import pandas as pd
    import biolang as bl
    from biolang.mcp import serve

    s = bl.Session()
    s["samples"] = pd.read_csv("samples.csv")
    serve(s, variables=["samples"])        # an MCP server on stdin and stdout

``serve`` needs the MCP SDK (``pip install "biolang[mcp]"``). Without it,
``tools`` gives the same tools as plain data, for any model API that takes
tool definitions::

    kit = tools(s, variables=["samples"])
    kit.definitions                         # [{"name", "description", "input_schema"}, ...]
    result = kit.call("eval", {"code": "nrow(samples)"})
    result.text, result.is_error            # the JSON text bl mcp would send

The tools, their descriptions and their input schemas are those of
``bl mcp``. Three things differ, because the session belongs to your program:

- ``reset_session`` is refused. The session keeps your variables; the
  assistant can overwrite a name with ``let`` or use new names.
- ``list_variables`` lists the names you pass as ``variables`` and the
  variables the assistant's own code defined. A value set with
  ``session[name] = value`` and not named in ``variables`` can still be used,
  but is not listed.
- The assistant's code runs with your program's permissions. The file,
  network and process limits ``bl mcp`` sets do not apply here.

``run_file`` reads a path relative to the current directory. Tables report
``dataset_label`` as null, since the Python package cannot read it yet.
"""

from __future__ import annotations

import ast
import base64
import contextlib
import copy
import difflib
import io
import json
import math
import os
import re
import tempfile
import warnings
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, Iterable, List, Mapping, Optional, Tuple, Union

from . import _BUILTINS, DNA, RNA, BioLangError, BioLangWarning, Matrix, Protein, Session, Table, Value
from . import session as _shared_session
from . import version as _version

__all__ = ["TOOL_DEFINITIONS", "ToolResult", "Tools", "tools", "serve"]

_STRING = "string"
_VAR = {"type": _STRING, "description": "Name of a Table variable in the session."}

TOOL_DEFINITIONS: List[Dict[str, Any]] = [
    {
        "name": "eval",
        "description": "Evaluate BioLang code in a persistent deterministic session and return exact structured results, stdout, and warnings.",
        "input_schema": {
            "type": "object",
            "properties": {
                "code": {"type": _STRING, "description": "BioLang source code to evaluate."},
            },
            "required": ["code"],
        },
    },
    {
        "name": "run_file",
        "description": "Execute a local .bl BioLang script file inside the persistent session.",
        "input_schema": {
            "type": "object",
            "properties": {
                "path": {"type": _STRING, "description": "Path to the .bl script file."},
            },
            "required": ["path"],
        },
    },
    {
        "name": "codebook",
        "description": "Return the SPSS/Stata-style variable dictionary (variable labels, value labels, declared missing codes, measurement levels, valid/missing counts) for a Table variable in the current session.",
        "input_schema": {
            "type": "object",
            "properties": {"var": dict(_VAR)},
            "required": ["var"],
        },
    },
    {
        "name": "inspect_table",
        "description": "Inspect a Table variable's schema, dimensions, and sample rows as JSON.",
        "input_schema": {
            "type": "object",
            "properties": {
                "var": dict(_VAR),
                "limit": {"type": "integer", "description": "Maximum number of rows to return (default 20, max 200)."},
            },
            "required": ["var"],
        },
    },
    {
        "name": "list_variables",
        "description": "List all user-defined variables in the current BioLang session with their types and summaries.",
        "input_schema": {"type": "object", "properties": {}},
    },
    {
        "name": "list_builtins",
        "description": "Search BioLang's built-in functions by what they do. Every word of the filter must appear in a function's name, signature, category or summary. Returns each match's signature and one-line summary.",
        "input_schema": {
            "type": "object",
            "properties": {
                "filter": {"type": _STRING, "description": "Words to search for, e.g. 'odds ratio', 'epidemic curve', 'read excel'."},
                "limit": {"type": "integer", "description": "Maximum number of functions to return (default 100, max 500)."},
            },
        },
    },
    {
        "name": "builtin_help",
        "description": "The exact signature, parameters, summary and example of one BioLang builtin. Look a function up here before calling it rather than guessing its arguments; a name that is not a builtin returns the nearest names.",
        "input_schema": {
            "type": "object",
            "properties": {
                "name": {"type": _STRING, "description": "The builtin's name, e.g. 'glm' or 'epi_curve'."},
            },
            "required": ["name"],
        },
    },
    {
        "name": "reset_session",
        "description": "Clear all user variables and restart the BioLang interpreter session.",
        "input_schema": {"type": "object", "properties": {}},
    },
]
"""The eight tools of ``bl mcp``: each a dict of ``name``, ``description`` and
``input_schema`` (a JSON Schema object), the shape the Anthropic Messages API
takes as a tool. MCP calls the schema ``inputSchema``; ``serve`` renames it."""

RESET_REFUSED = (
    "reset_session is not available here: this BioLang session belongs to the program "
    "that started these tools, and it keeps its variables. Overwrite a variable with "
    "let, or use new names."
)

# The most characters of a value's printed form returned as `display`, as bl mcp.
_DISPLAY_LIMIT = 4000
_IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*\Z")
_WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
_KEYWORDS = frozenset(
    "let const fn if else for in while return true false nil match import as and or not "
    "break continue mut struct enum then do with from".split()
)


@dataclass(frozen=True)
class ToolResult:
    """What one tool call returned.

    ``text`` is the tool's answer, usually pretty-printed JSON, exactly what
    ``bl mcp`` sends as the call's text content. ``is_error`` is true when the
    call failed (bad arguments, a BioLang error, an unknown tool). ``images``
    holds PNG pictures, base64-encoded: a plot the code returned.
    ``str(result)`` is ``text``.
    """

    text: str
    """The tool's answer, usually pretty-printed JSON; what ``bl mcp`` sends as text."""
    is_error: bool = False
    """True when the call failed: bad arguments, a BioLang error or an unknown tool."""
    images: Tuple[str, ...] = field(default=())
    """PNG pictures, base64-encoded: a plot the code returned."""

    def __str__(self) -> str:
        return self.text

    def content(self) -> List[Dict[str, Any]]:
        """The result as MCP content blocks: one text block, then an image
        block (``{"type": "image", "data", "mimeType": "image/png"}``) for
        each picture."""
        blocks: List[Dict[str, Any]] = [{"type": "text", "text": self.text}]
        blocks.extend({"type": "image", "data": data, "mimeType": "image/png"} for data in self.images)
        return blocks


class Tools:
    """The ``bl mcp`` tools over one BioLang session. Made by :func:`tools`.

    ``definitions`` lists the tools (see :data:`TOOL_DEFINITIONS`); ``call``
    runs one. Calls run one at a time on the caller's thread: BioLang's
    printing is captured while a call runs, so it never reaches stdout.
    """

    def __init__(self, session: Session, variables: Union[Mapping[str, Any], Iterable[str], None] = None):
        """Use :func:`tools` instead. ``variables`` names the session variables
        ``list_variables`` reports (a mapping sets them first)."""
        self.session = session
        """The BioLang session the tools use."""
        self.definitions: List[Dict[str, Any]] = copy.deepcopy(TOOL_DEFINITIONS)
        """The tool definitions: dicts of ``name``, ``description``, ``input_schema``."""
        self._declared: set = set()  # names the program asked to have listed
        self._seen: set = set()  # every word in the code the tools ran
        if variables is not None:
            self.add_variables(variables)

    def add_variables(self, variables: Union[Mapping[str, Any], Iterable[str]]) -> None:
        """Have ``list_variables`` list these names. A mapping's values are
        set in the session first, under its keys; a list names variables the
        session already has."""
        if isinstance(variables, Mapping):
            for name, value in variables.items():
                self.session[name] = value
                self._declared.add(name)
        elif isinstance(variables, str):
            self._declared.add(variables)
        else:
            self._declared.update(variables)

    def call(self, name: str, arguments: Optional[Mapping[str, Any]] = None) -> ToolResult:
        """Run the tool ``name`` with ``arguments`` (the JSON object the
        model sent) and return its result. Never raises for a failed call:
        the failure comes back with ``is_error`` set."""
        args = arguments if isinstance(arguments, Mapping) else {}
        try:
            return self._dispatch(name, args)
        except BioLangError as error:
            return ToolResult(str(error), True)

    # The tools, in bl mcp's order.

    def _dispatch(self, name: str, args: Mapping[str, Any]) -> ToolResult:
        if name == "eval":
            code = _string(args, "code")
            if code is None:
                return _missing("code")
            return self._eval(code)
        if name == "run_file":
            path = _string(args, "path")
            if path is None:
                return _missing("path")
            try:
                source = Path(path).read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError) as error:
                return ToolResult(f"Cannot read '{path}': {error}", True)
            return self._eval(source)
        if name == "codebook":
            var = _string(args, "var")
            if var is None:
                return _missing("var")
            return self._codebook(var)
        if name == "inspect_table":
            var = _string(args, "var")
            if var is None:
                return _missing("var")
            return self._inspect_table(var, _limit(args, 20, 200))
        if name == "list_variables":
            return self._list_variables()
        if name == "builtin_help":
            wanted = _string(args, "name")
            if wanted is None:
                return _missing("name")
            return _builtin_help(wanted)
        if name == "list_builtins":
            words = _string(args, "filter") or ""
            return _list_builtins(words, _limit(args, 100, 500))
        if name == "reset_session":
            return ToolResult(RESET_REFUSED, True)
        return ToolResult(f"Unknown tool '{name}'", True)

    def _eval(self, code: str) -> ToolResult:
        # A name the code defines is among its words; list_variables keeps
        # the words that name a variable.
        self._seen.update(word for word in _WORD.findall(code) if word not in _KEYWORDS)
        stdout = io.StringIO()
        caught: List[str] = []
        others: list = []
        with warnings.catch_warnings(record=True) as seen, contextlib.redirect_stdout(stdout):
            warnings.simplefilter("always")
            try:
                value = self.session.eval(code)
                failure: Optional[BioLangError] = None
            except BioLangError as error:
                value, failure = None, error
        for item in seen:
            if issubclass(item.category, BioLangWarning):
                caught.append(str(item.message))
            else:
                others.append(item)
        for item in others:
            warnings.warn_explicit(item.message, item.category, item.filename, item.lineno)
        printed, warned = stdout.getvalue(), "\n".join(caught)

        if failure is not None:
            # Code that does not parse is reported as bl mcp reports it.
            message = str(failure)
            if message.startswith("ParseError:"):
                return ToolResult(f"Parse error:\n{message}", True)
            if message.startswith("SyntaxError:"):
                return ToolResult(f"Lexer error: {message}", True)
            return ToolResult(_pretty({"error": str(failure), "stdout": printed, "warnings": warned}), True)

        if isinstance(value, str) and value.lstrip().startswith("<svg"):
            png = self._png(value)
            return ToolResult(
                _pretty({
                    "type": "Plot",
                    "display": "a plot, attached as a PNG image" if png
                    else "a plot (SVG) that could not be rendered as an image here",
                    "svg_characters": len(value),
                    "stdout": printed,
                    "warnings": warned,
                }),
                False,
                (png,) if png else (),
            )
        return ToolResult(_pretty({
            "type": self._type_of(value),
            "value": self._to_json(value, 50),
            "display": _shorten(self._display(value), _DISPLAY_LIMIT),
            "stdout": printed,
            "warnings": warned,
        }))

    def _png(self, svg: str) -> Optional[str]:
        handle, path = tempfile.mkstemp(suffix=".png")
        os.close(handle)
        try:
            with contextlib.redirect_stdout(io.StringIO()), warnings.catch_warnings():
                warnings.simplefilter("ignore")
                self.session.call("save_png", svg, path)
            data = Path(path).read_bytes()
            return base64.b64encode(data).decode("ascii") if data else None
        except (BioLangError, OSError):
            return None
        finally:
            with contextlib.suppress(OSError):
                os.unlink(path)

    def _table_named(self, var: str) -> Optional[ToolResult]:
        """An error result unless ``var`` names a Table in the session."""
        kind = self._type_named(var)
        if kind is None:
            return ToolResult(f"Variable '{var}' is not defined in the current session", True)
        if kind != "Table":
            return ToolResult(f"Variable '{var}' has type {kind}, expected Table", True)
        return None

    def _codebook(self, var: str) -> ToolResult:
        problem = self._table_named(var)
        if problem is not None:
            return problem
        facts = self._quiet_eval(
            f"{{nrow: nrow({var}), ncol: ncol({var}), book: codebook({var}), "
            f"meta: colnames({var}) |> map(|c| col_meta({var}, c))}}"
        )
        book = facts["book"]
        index = {column: book.columns.index(column) for column in ("dtype", "n_valid", "n_missing")}
        columns = []
        for row, meta in zip(book.rows, facts["meta"]):
            columns.append({
                "column": meta["column"],
                "dtype": row[index["dtype"]],
                "measure": meta.get("measure"),
                "label": meta.get("label"),
                "n_valid": row[index["n_valid"]],
                "n_missing": row[index["n_missing"]],
                "missing_codes": [self._short(code) for code in meta.get("missing_values") or []],
                "value_labels": {str(key): str(text) for key, text in (meta.get("value_labels") or {}).items()},
            })
        return ToolResult(_pretty({
            "variable": var,
            "dataset_label": None,
            "nrow": facts["nrow"],
            "ncol": facts["ncol"],
            "columns": columns,
        }))

    def _inspect_table(self, var: str, limit: int) -> ToolResult:
        problem = self._table_named(var)
        if problem is not None:
            return problem
        facts = self._quiet_eval(f"{{nrow: nrow({var}), book: codebook({var}), head: head({var}, {limit})}}")
        return ToolResult(_pretty(self._table_json(facts["head"], limit, facts["nrow"], facts["book"])))

    def _list_variables(self) -> ToolResult:
        found = []
        for name in sorted(self._declared | self._seen):
            kind = self._type_named(name)
            if kind is None:
                self._seen.discard(name)
                continue
            # A builtin's name is listed only when a variable has taken it.
            if name in _BUILTINS and name not in self._declared and kind == "Function":
                continue
            if kind == "Table":
                rows, cols = self._quiet_eval(f"[nrow({name}), ncol({name})]")
                summary = f"Table({rows} rows x {cols} cols)"
            elif kind == "List":
                summary = f"List(len={self._quiet_eval(f'len({name})')})"
            elif kind in ("Record", "Map"):
                summary = f"Record({self._quiet_eval(f'len(keys({name}))')} keys)"
            else:
                summary = _shorten(self._display_named(name, kind), 80)
            found.append({"name": name, "type": kind, "summary": summary})
        return ToolResult(_pretty({"variables": found}))

    # Values: their BioLang type, printed form, and JSON as bl mcp gives them.

    def _quiet_eval(self, source: str) -> Any:
        with contextlib.redirect_stdout(io.StringIO()), warnings.catch_warnings():
            warnings.simplefilter("ignore")
            return self.session.eval(source)

    def _type_named(self, name: str) -> Optional[str]:
        if not _IDENTIFIER.match(name) or name in _KEYWORDS:
            return None
        try:
            return self._quiet_eval(f"type({name})")
        except BioLangError:
            return None

    def _display_named(self, name: str, kind: str) -> str:
        shown = self._quiet_eval(f"str({name})")
        return f"{kind}({shown})" if kind in ("DNA", "RNA", "Protein") else shown

    def _type_of(self, value: Any) -> str:
        if value is None:
            return "Nil"
        if isinstance(value, bool):
            return "Bool"
        if isinstance(value, int):
            return "Int"
        if isinstance(value, float):
            return "Float"
        if isinstance(value, str):
            return "Str"
        if isinstance(value, list):
            return "List"
        if isinstance(value, dict):
            return "Record"
        if isinstance(value, tuple):
            return "Tuple"
        if isinstance(value, (set, frozenset)):
            return "Set"
        for kind in (DNA, RNA, Protein, Table, Matrix):
            if isinstance(value, kind):
                return kind.__name__
        if isinstance(value, Value):
            return value.type
        return str(self.session.call("type", value))

    def _display(self, value: Any) -> str:
        if isinstance(value, str):
            return value
        if isinstance(value, (DNA, RNA, Protein)):
            return f"{type(value).__name__}({value})"
        return str(self.session.call("str", value))

    def _short(self, value: Any) -> str:
        if isinstance(value, str):
            return value
        return self._display(value)

    def _to_json(self, value: Any, limit: int) -> Any:
        if value is None or isinstance(value, (bool, int, str)):
            return value
        if isinstance(value, float):
            if math.isfinite(value):
                return value
            return "NaN" if math.isnan(value) else ("inf" if value > 0 else "-inf")
        if isinstance(value, list):
            if len(value) > limit:
                return {
                    "items": [self._to_json(item, limit) for item in value[:limit]],
                    "length": len(value),
                    "truncated": True,
                }
            return [self._to_json(item, limit) for item in value]
        if isinstance(value, dict):
            return {str(key): self._to_json(item, limit) for key, item in value.items()}
        if isinstance(value, Table):
            book = self.session.call("codebook", value)
            return self._table_json(value, limit, len(value.rows), book)
        if isinstance(value, Matrix):
            return {
                "nrow": value.nrow,
                "ncol": value.ncol,
                "row_names": value.row_names,
                "col_names": value.col_names,
                "rows": [[self._to_json(x, limit) for x in row] for row in value.rows()[:limit]],
                "truncated": value.nrow > limit,
            }
        return self._display(value)

    def _table_json(self, table: Table, limit: int, nrow: int, book: Table) -> Dict[str, Any]:
        dtype = book.columns.index("dtype")
        columns = list(table.columns)
        return {
            "dataset_label": None,
            "nrow": nrow,
            "ncol": len(columns),
            "columns": columns,
            "dtypes": [row[dtype] for row in book.rows],
            "rows": [
                {column: self._to_json(cell, 20) for column, cell in zip(columns, row)}
                for row in list(table.rows)[:limit]
            ],
            "truncated": nrow > limit,
        }


def tools(
    session: Optional[Session] = None,
    *,
    variables: Union[Mapping[str, Any], Iterable[str], None] = None,
) -> Tools:
    """The ``bl mcp`` tools over ``session`` (the module's shared session
    when omitted), as plain data and a dispatcher.

    ``variables`` names the variables ``list_variables`` should show: a list
    of names the session already has, or a mapping of names to values, which
    are set in the session first.
    """
    return Tools(session if session is not None else _shared_session(), variables)


def serve(
    session: Optional[Session] = None,
    *,
    name: str = "biolang",
    variables: Union[Mapping[str, Any], Iterable[str], None] = None,
) -> None:
    """Run an MCP server on stdin and stdout until the client disconnects,
    offering the ``bl mcp`` tools over ``session`` (the module's shared
    session when omitted). ``name`` is the server name the client sees;
    ``variables`` is as for :func:`tools`.

    Needs the MCP SDK: ``pip install "biolang[mcp]"``. Point an MCP client
    at the script that calls this, as you would at ``bl mcp``.
    """
    try:
        import anyio
        from mcp.server.stdio import stdio_server
    except ImportError as error:
        raise ImportError(
            f'biolang.mcp.serve needs the MCP SDK ({error}); install it with: pip install "biolang[mcp]"'
        ) from error
    server = _server(tools(session, variables=variables), name)

    async def run() -> None:
        async with stdio_server() as (read_stream, write_stream):
            await server.run(read_stream, write_stream, server.create_initialization_options())

    anyio.run(run)


def _server(kit: Tools, name: str) -> Any:
    """A low-level MCP server for ``kit``, for the installed MCP SDK (1.x or 2.x)."""
    import inspect

    from mcp import types
    from mcp.server.lowlevel import Server

    listed = [
        types.Tool.model_validate({
            "name": item["name"],
            "description": item["description"],
            "inputSchema": item["input_schema"],
        })
        for item in kit.definitions
    ]

    def answer(tool: str, arguments: Any) -> Any:
        result = kit.call(tool, arguments if isinstance(arguments, Mapping) else {})
        return types.CallToolResult.model_validate({"content": result.content(), "isError": result.is_error})

    if "on_call_tool" in inspect.signature(Server.__init__).parameters:
        async def list_tools(context: Any, params: Any) -> Any:
            return types.ListToolsResult(tools=listed)

        async def call_tool(context: Any, params: Any) -> Any:
            return answer(params.name, params.arguments)

        return Server(name, version=_version(), on_list_tools=list_tools, on_call_tool=call_tool)

    server = Server(name, version=_version())

    @server.list_tools()
    async def list_tools_v1() -> Any:
        return listed

    # bl mcp's own messages name a missing argument; the SDK's schema check
    # would answer first with its own.
    try:
        register = server.call_tool(validate_input=False)
    except TypeError:
        register = server.call_tool()

    @register
    async def call_tool_v1(tool: str, arguments: Any) -> Any:
        return answer(tool, arguments)

    return server


# Builtin metadata, read from the signatures and summaries in the package's
# own stubs (biolang/__init__.pyi).

_CATALOG: Optional[List[Dict[str, Any]]] = None


def _catalog() -> List[Dict[str, Any]]:
    global _CATALOG
    if _CATALOG is None:
        entries: Dict[str, Dict[str, Any]] = {}
        stub = Path(__file__).with_name("__init__.pyi")
        try:
            tree = ast.parse(stub.read_text(encoding="utf-8"))
        except (OSError, SyntaxError):
            tree = ast.Module(body=[], type_ignores=[])
        for node in tree.body:
            if not isinstance(node, ast.FunctionDef):
                continue
            doc = ast.get_docstring(node)
            entry = _entry_from_doc(doc) if doc else None
            if entry and entry["name"] in _BUILTINS:
                entries[entry["name"]] = entry
        for name in _BUILTINS:
            entries.setdefault(name, {
                "name": name, "signature": f"{name}(...)", "category": None,
                "summary": "BioLang builtin.", "parameters": [], "returns": None, "example": None,
            })
        _CATALOG = [entries[name] for name in sorted(entries)]
    return _CATALOG


def _entry_from_doc(doc: str) -> Optional[Dict[str, Any]]:
    parts = doc.split("\n\n")
    signature = parts[0].strip()
    head = signature.split("(", 1)[0].strip()
    if not _IDENTIFIER.match(head):
        return None
    summary = parts[1].strip() if len(parts) > 1 and not parts[1].startswith("Example") else ""
    example = None
    for index, part in enumerate(parts):
        if part.strip().startswith("Example") and index + 1 < len(parts):
            example = "\n".join(line.strip() for line in "\n\n".join(parts[index + 1:]).splitlines()).strip()
            break
    returns = signature.split("→", 1)[1].strip() if "→" in signature else None
    return {
        "name": head,
        "signature": signature,
        "category": None,
        "summary": summary,
        "parameters": _parameters(signature),
        "returns": returns,
        "example": example,
    }


def _parameters(signature: str) -> List[str]:
    """The parameters between a signature's outer parentheses, split on the
    commas that are not inside brackets: ``f(a, {b, c}?)`` gives a, {b, c}?."""
    start = signature.find("(")
    if start < 0:
        return []
    depth, current, found = 0, "", []
    for char in signature[start + 1:]:
        if char in "([{":
            depth += 1
        elif char in ")]}":
            if depth == 0:
                break
            depth -= 1
        if char == "," and depth == 0:
            found.append(current.strip())
            current = ""
        else:
            current += char
    if current.strip():
        found.append(current.strip())
    return found


def _list_builtins(words: str, limit: int) -> ToolResult:
    wanted = [word.lower() for word in words.split()]
    matches = [
        entry for entry in _catalog()
        if all(
            word in f"{entry['name']} {entry['signature']} {entry['category'] or ''} {entry['summary']}".lower()
            for word in wanted
        )
    ]
    shown = [
        {"name": entry["name"], "signature": entry["signature"], "summary": entry["summary"]}
        for entry in matches[:limit]
    ]
    return ToolResult(_pretty({"total_matches": len(matches), "returned": len(shown), "builtins": shown}))


def _builtin_help(name: str) -> ToolResult:
    catalog = _catalog()
    for entry in catalog:
        if entry["name"] == name:
            return ToolResult(_pretty(dict(entry)))
    names = [entry["name"] for entry in catalog]
    suggestions = difflib.get_close_matches(name, names, n=3, cutoff=0.75)
    lower = name.lower()
    for candidate in names:
        if len(suggestions) >= 6:
            break
        if lower and lower in candidate and candidate not in suggestions:
            suggestions.append(candidate)
    if suggestions:
        return ToolResult(f"'{name}' is not a BioLang builtin. Did you mean: {', '.join(suggestions)}?", True)
    return ToolResult(
        f"'{name}' is not a BioLang builtin. Search with list_builtins, e.g. {{\"filter\": \"odds ratio\"}}.",
        True,
    )


def _string(args: Mapping[str, Any], key: str) -> Optional[str]:
    value = args.get(key)
    return value if isinstance(value, str) else None


def _missing(key: str) -> ToolResult:
    return ToolResult(f"Missing required string parameter '{key}'", True)


def _limit(args: Mapping[str, Any], default: int, most: int) -> int:
    value = args.get("limit")
    if isinstance(value, bool) or not isinstance(value, int) or value < 0:
        return default
    return min(value, most)


def _shorten(text: str, limit: int) -> str:
    return text if len(text) <= limit else text[:limit] + "..."


def _pretty(document: Any) -> str:
    return json.dumps(document, indent=2, ensure_ascii=False)
