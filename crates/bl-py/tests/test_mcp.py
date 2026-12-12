"""biolang.mcp: the bl mcp tools over a session the Python program owns."""

import base64
import json
import os
import tempfile
import unittest

import biolang as bl
from biolang.mcp import RESET_REFUSED, TOOL_DEFINITIONS, tools

try:
    import pandas
except ImportError:  # pragma: no cover
    pandas = None
try:
    import anyio
    import mcp  # noqa: F401 - only to learn whether the SDK is installed
except ImportError:  # pragma: no cover
    mcp = None

BL_MCP_TOOLS = ["eval", "run_file", "codebook", "inspect_table", "list_variables",
                "list_builtins", "builtin_help", "reset_session"]


def parsed(result):
    return json.loads(result.text)


class Matrices(unittest.TestCase):
    def test_a_matrix_keeps_its_numbers(self):
        result = tools(bl.Session()).call("eval", {"code": "matrix([[1 / 3, 2], [3, 4]])"})
        self.assertEqual(parsed(result)["value"], {
            "nrow": 2, "ncol": 2, "row_names": None, "col_names": None,
            "rows": [[1 / 3, 2.0], [3.0, 4.0]], "truncated": False})


class Definitions(unittest.TestCase):
    def test_the_tools_are_those_of_bl_mcp(self):
        kit = tools(bl.Session())
        self.assertEqual([tool["name"] for tool in kit.definitions], BL_MCP_TOOLS)
        for tool in kit.definitions:
            self.assertEqual(set(tool), {"name", "description", "input_schema"})
            self.assertEqual(tool["input_schema"]["type"], "object")
        evaluate = kit.definitions[0]
        self.assertEqual(evaluate["input_schema"]["required"], ["code"])
        self.assertTrue(evaluate["description"].startswith("Evaluate BioLang code in a persistent"))

    def test_the_definitions_match_bl_mcps_source(self):
        source = os.path.join(os.path.dirname(__file__), "..", "..", "bl-cli", "src", "mcp.rs")
        if not os.path.isfile(source):
            self.skipTest("bl mcp's source is not beside the package")
        with open(source, encoding="utf-8") as handle:
            rust = handle.read()
        start = rust.index("json!(", rust.index("fn tool_definitions()")) + len("json!(")
        end = rust.index("\n    ])\n", start) + len("\n    ]")
        expected = [
            {"name": tool["name"], "description": tool["description"], "input_schema": tool["inputSchema"]}
            for tool in json.loads(rust[start:end])
        ]
        self.assertEqual(tools(bl.Session()).definitions, expected)

    def test_definitions_are_a_copy(self):
        kit = tools(bl.Session())
        kit.definitions[0]["name"] = "changed"
        self.assertEqual(TOOL_DEFINITIONS[0]["name"], "eval")


class Evaluation(unittest.TestCase):
    def setUp(self):
        self.session = bl.Session()
        self.kit = tools(self.session)

    def tearDown(self):
        self.session.close()

    def test_a_value_with_what_was_printed(self):
        result = self.kit.call("eval", {"code": 'println("hi")\nlet x = 2\nx * 1.5'})
        self.assertFalse(result.is_error)
        self.assertEqual(parsed(result), {
            "type": "Float", "value": 3.0, "display": "3.0", "stdout": "hi\n", "warnings": "",
        })
        self.assertEqual(self.session["x"], 2)

    def test_printing_never_reaches_stdout(self):
        import contextlib
        import io
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.kit.call("eval", {"code": 'println("captured")'})
        self.assertEqual(out.getvalue(), "")

    def test_warnings_are_returned(self):
        result = self.kit.call("eval", {"code": """
            let a = table({chrom: ["chr1"], start: [0], end: [10]})
            let b = table({chrom: ["1"], start: [0], end: [10]})
            bed_intersect(a, b) |> nrow()
        """})
        self.assertIn("chr", parsed(result)["warnings"])

    def test_an_error(self):
        result = self.kit.call("eval", {"code": "1 / 0"})
        self.assertTrue(result.is_error)
        self.assertIn("division by zero", parsed(result)["error"])

    def test_code_that_does_not_parse(self):
        result = self.kit.call("eval", {"code": "(1, 2"})
        self.assertTrue(result.is_error)
        self.assertTrue(result.text.startswith("Parse error:\n"), result.text)

    def test_a_long_list_is_cut_to_fifty_items(self):
        value = parsed(self.kit.call("eval", {"code": "range(0, 60)"}))["value"]
        self.assertEqual((len(value["items"]), value["length"], value["truncated"]), (50, 60, True))

    def test_a_plot_comes_back_as_a_png(self):
        result = self.kit.call("eval", {"code": "scatter([1, 2, 3], [4, 5, 6])"})
        self.assertFalse(result.is_error, result.text)
        self.assertEqual(parsed(result)["type"], "Plot")
        self.assertNotIn("<svg", result.text)
        self.assertEqual(len(result.images), 1)
        self.assertEqual(base64.b64decode(result.images[0])[:4], b"\x89PNG")
        self.assertEqual(result.content()[1]["mimeType"], "image/png")

    def test_run_file_reads_a_path_from_the_current_directory(self):
        with tempfile.TemporaryDirectory() as folder:
            with open(os.path.join(folder, "script.bl"), "w", encoding="utf-8") as script:
                script.write("let from_file = 41 + 1\nfrom_file\n")
            before = os.getcwd()
            os.chdir(folder)
            try:
                result = self.kit.call("run_file", {"path": "script.bl"})
            finally:
                os.chdir(before)
        self.assertEqual(parsed(result)["value"], 42)
        missing = self.kit.call("run_file", {"path": "no-such-script.bl"})
        self.assertTrue(missing.is_error)
        self.assertTrue(missing.text.startswith("Cannot read 'no-such-script.bl':"))


class Arguments(unittest.TestCase):
    def test_bl_mcp_messages(self):
        kit = tools(bl.Session())
        for name, key in [("eval", "code"), ("run_file", "path"), ("codebook", "var"),
                          ("inspect_table", "var"), ("builtin_help", "name")]:
            result = kit.call(name, {})
            self.assertTrue(result.is_error)
            self.assertEqual(result.text, f"Missing required string parameter '{key}'")
        unknown = kit.call("nope", {})
        self.assertEqual((unknown.text, unknown.is_error), ("Unknown tool 'nope'", True))

    def test_reset_is_refused_and_the_variables_stay(self):
        session = bl.Session()
        session.eval("let kept = 1")
        result = tools(session).call("reset_session", {})
        self.assertEqual((result.text, result.is_error), (RESET_REFUSED, True))
        self.assertEqual(session["kept"], 1)


@unittest.skipIf(pandas is None, "pandas is not installed")
class HostTables(unittest.TestCase):
    """A table the program set is what the assistant inspects."""

    def setUp(self):
        self.session = bl.Session()
        self.session["visits"] = pandas.DataFrame({
            "site": ["north", "south", "east"],
            "count": [12.0, 7.5, None],
        })
        self.kit = tools(self.session, variables=["visits"])

    def tearDown(self):
        self.session.close()

    def test_eval_sees_the_host_table(self):
        result = parsed(self.kit.call("eval", {"code": "visits |> nrow()"}))
        self.assertEqual(result["value"], 3)
        table = parsed(self.kit.call("eval", {"code": "visits"}))["value"]
        self.assertEqual(table["columns"], ["site", "count"])
        self.assertEqual(table["dtypes"], ["str", "dbl"])
        self.assertEqual(table["rows"][0], {"site": "north", "count": 12.0})

    def test_list_variables_names_the_host_table_and_the_assistants_own(self):
        self.kit.call("eval", {"code": "let big = visits |> filter(|r| r.count > 10)"})
        listing = parsed(self.kit.call("list_variables", {}))["variables"]
        self.assertEqual(listing, [
            {"name": "big", "type": "Table", "summary": "Table(1 rows x 2 cols)"},
            {"name": "visits", "type": "Table", "summary": "Table(3 rows x 2 cols)"},
        ])

    def test_inspect_table(self):
        result = parsed(self.kit.call("inspect_table", {"var": "visits", "limit": 2}))
        self.assertEqual(result["nrow"], 3)
        self.assertEqual(result["ncol"], 2)
        self.assertEqual(result["dtypes"], ["str", "dbl"])
        self.assertEqual(len(result["rows"]), 2)
        self.assertTrue(result["truncated"])
        not_a_table = self.kit.call("eval", {"code": "let n = 1"})
        self.assertFalse(not_a_table.is_error)
        wrong = self.kit.call("inspect_table", {"var": "n"})
        self.assertEqual(wrong.text, "Variable 'n' has type Int, expected Table")
        absent = self.kit.call("inspect_table", {"var": "absent"})
        self.assertEqual(absent.text, "Variable 'absent' is not defined in the current session")

    def test_codebook_counts_missing_values_and_reads_labels(self):
        self.kit.call("eval", {"code": 'let visits = visits |> set_var_label("count", "Visits per week")'})
        book = parsed(self.kit.call("codebook", {"var": "visits"}))
        self.assertEqual(book["variable"], "visits")
        count = book["columns"][1]
        self.assertEqual((count["column"], count["label"]), ("count", "Visits per week"))
        self.assertEqual((count["n_valid"], count["n_missing"]), (2, 1))

    def test_a_mapping_sets_the_values(self):
        session = bl.Session()
        kit = tools(session, variables={"scores": [1, 2, 3]})
        self.assertEqual(session["scores"], [1, 2, 3])
        listing = parsed(kit.call("list_variables", {}))["variables"]
        self.assertEqual(listing, [{"name": "scores", "type": "List", "summary": "List(len=3)"}])


class Builtins(unittest.TestCase):
    def test_help_and_search(self):
        kit = tools(bl.Session())
        help_text = parsed(kit.call("builtin_help", {"name": "gc_content"}))
        self.assertEqual(help_text["name"], "gc_content")
        self.assertTrue(help_text["signature"].startswith("gc_content("))
        self.assertEqual(help_text["parameters"][0], "seq")
        near = kit.call("builtin_help", {"name": "gccontent"})
        self.assertTrue(near.is_error)
        self.assertIn("Did you mean: gc_content", near.text)
        found = parsed(kit.call("list_builtins", {"filter": "epidemic curve"}))
        self.assertIn("epi_curve", [entry["name"] for entry in found["builtins"]])
        capped = parsed(kit.call("list_builtins", {"limit": 3}))
        self.assertEqual(capped["returned"], 3)
        self.assertGreater(capped["total_matches"], 500)


@unittest.skipIf(mcp is None, "the MCP SDK is not installed")
class Server(unittest.TestCase):
    """The MCP server, driven in-process by the SDK's own client."""

    def test_a_client_lists_and_calls_the_tools(self):
        from biolang.mcp import _server

        session = bl.Session()
        session["greeting"] = "hello"
        server = _server(tools(session, variables=["greeting"]), "biolang-test")

        async def exchange():
            async with _connected(server) as client:
                listed = await client.list_tools()
                answer = await client.call_tool("eval", {"code": "greeting + \" world\""})
                refused = await client.call_tool("reset_session", {})
                return listed, answer, refused

        listed, answer, refused = (part.model_dump(by_alias=True) for part in anyio.run(exchange))
        self.assertEqual([tool["name"] for tool in listed["tools"]], BL_MCP_TOOLS)
        self.assertEqual(listed["tools"][0]["inputSchema"]["required"], ["code"])
        self.assertFalse(answer["isError"])
        self.assertEqual(json.loads(answer["content"][0]["text"])["value"], "hello world")
        self.assertTrue(refused["isError"])


def _connected(server):
    """An MCP client session connected to ``server`` in memory, for the MCP
    SDK 2.x (``mcp.Client``) or 1.x (``create_connected_server_and_client_session``)."""
    try:
        from mcp import Client
    except ImportError:
        from mcp.shared.memory import create_connected_server_and_client_session
        return create_connected_server_and_client_session(server)
    return Client(server)


if __name__ == "__main__":
    unittest.main()
