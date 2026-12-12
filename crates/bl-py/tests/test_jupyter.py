"""The %%biolang cell magic, with a stand-in for the notebook, and with
IPython itself when it is installed. No Jupyter is needed."""

import contextlib
import io
import subprocess
import sys
import unittest

import biolang as bl
from biolang import jupyter

try:
    from IPython.core.interactiveshell import InteractiveShell
    from IPython.utils.capture import capture_output
except ImportError:  # pragma: no cover
    InteractiveShell = None


class Shell:
    """As much of IPython's shell as the extension uses."""

    def __init__(self):
        self.user_ns = {}
        self.registered = {}

    def register_magic_function(self, function, magic_kind, magic_name):
        self.registered[magic_name] = (magic_kind, function)


class WithoutIPython(unittest.TestCase):
    def setUp(self):
        self.shell = Shell()
        self.figures = []
        self.run = jupyter._magic(self.shell, self.figures.append)
        self.run("--reset", "")

    def refused(self, *arguments):
        with self.assertRaises(Exception) as raised:
            self.run(*arguments)
        self.assertNotIsInstance(raised.exception, bl.BioLangError)
        return str(raised.exception)

    def test_load_ext_registers_the_magic(self):
        bl.load_ipython_extension(self.shell)
        self.assertEqual(self.shell.registered["biolang"][0], "line_cell")

    def test_importing_biolang_does_not_import_ipython(self):
        code = "import sys, biolang; assert 'IPython' not in sys.modules and 'biolang.jupyter' not in sys.modules"
        subprocess.run([sys.executable, "-c", code], check=True)

    def test_the_last_value_is_the_result(self):
        self.assertEqual(self.run("", "let x = 20\nx + 1"), 21)
        self.assertIsNone(self.run("", "let x = 20"))
        self.assertIsNone(self.run("", "\n"))
        self.assertEqual(self.run('gc_content(dna"GGCA")'), 0.75)

    def test_cells_share_one_session_with_the_module(self):
        self.run("", "let shared = 5\nfn double(n) { n * 2 }")
        self.assertEqual(self.run("", "double(shared)"), 10)
        self.assertEqual(bl.eval("double(shared)"), 10)
        with self.assertRaises(bl.BioLangError):
            self.run("--reset", "shared")

    def test_variables_go_in_and_come_out(self):
        self.shell.user_ns.update(n=3, data={"counts": [1, 2, 3]}, frame=bl.Table(["g"], [["TP53"], ["MYC"]]))
        self.run("-i n,frame --out top,total", 'let top = frame |> filter(|r| r.g == "MYC")\nlet total = n * 2')
        self.assertEqual(self.shell.user_ns["total"], 6)
        self.assertEqual(self.shell.user_ns["top"], bl.Table(["g"], [["MYC"]]))
        self.assertEqual(self.run("-i names=frame.columns names"), ["g"])
        self.assertEqual(self.run("-i n -i frame", "n + nrow(frame)"), 5)

    def test_variables_of_a_function_are_found_first(self):
        self.shell.user_ns["n"] = 1
        self.assertEqual(self.run("-i n n + 1", None, {"n": 10}), 11)

    def test_a_pandas_frame_goes_in(self):
        try:
            import pandas
        except ImportError:
            self.skipTest("pandas is not installed")
        self.shell.user_ns["df"] = pandas.DataFrame({"gene": ["A", "B"], "count": [1, 5]})
        result = self.run("-i df", "df |> filter(|r| r.count > 2)")
        self.assertEqual(result.to_dicts(), [{"gene": "B", "count": 5}])

    def test_a_figure_is_a_figure(self):
        drawn = self.run("-o kept", "let kept = scatter([1, 2], [3, 4])\nkept")
        for figure in (drawn, self.shell.user_ns["kept"]):
            self.assertIsInstance(figure, jupyter.Figure)
            self.assertTrue(figure._repr_svg_().startswith("<svg"))
            self.assertLess(len(repr(figure)), 60)
        # It goes back as the text it is.
        self.shell.user_ns["drawn"] = drawn
        self.assertEqual(self.run("-i drawn type(drawn)"), "Str")

    def test_a_printed_figure_is_shown_and_text_is_printed(self):
        with contextlib.redirect_stdout(io.StringIO()) as printed:
            value = self.run("", 'println("before")\nprintln(scatter([1], [2]))\nprintln("<svg is a word")')
        self.assertIsNone(value)
        self.assertEqual(printed.getvalue(), "before\n<svg is a word\n")
        self.assertEqual([type(f) for f in self.figures], [jupyter.Figure])

    def test_what_ran_before_an_error_stays(self):
        with contextlib.redirect_stdout(io.StringIO()) as printed:
            with self.assertRaises(bl.BioLangError) as raised:
                self.run("-o never", 'let early = 1\nprintln("ran")\nearly + nothing_here')
        self.assertEqual(printed.getvalue(), "ran\n")
        self.assertEqual(self.run("early"), 1)
        self.assertNotIn("never", self.shell.user_ns)
        shown = "\n".join(raised.exception._render_traceback_())
        self.assertTrue(shown.startswith("NameError: "), shown)
        self.assertEqual(shown.count("NameError"), 1)
        self.assertIn("line 3", shown)

    def test_wrong_use_is_said(self):
        self.assertIn("no Python variable 'absent'", self.refused("-i absent 1"))
        self.assertIn("'2x' is neither", self.refused("-i 2x 1"))
        self.assertIn("'a.b' is not one", self.refused("-o a.b 1"))
        self.assertIn("-i needs names", self.refused("-i"))
        self.assertIn("goes below it", self.refused("let a = 1", "a"))

    def test_code_may_start_with_a_minus(self):
        self.assertEqual(self.run("-5 + 3"), -2)

    def test_a_matrix_is_a_table_in_a_notebook(self):
        html = bl.Matrix(2, 2, [1, 0.25, 3, 4], ["<r>", "s"], ["a", "b"])._repr_html_()
        self.assertIn("<th>&lt;r&gt;</th><td>1</td><td>0.25</td>", html)
        wide = bl.Matrix(30, 20, [0] * 600)._repr_html_()
        self.assertEqual((wide.count("<tr>"), wide.count("<td>0</td>")), (21, 240))


@unittest.skipIf(InteractiveShell is None, "IPython is not installed")
class WithIPython(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.shell = InteractiveShell.instance()
        cls.shell.run_cell("%load_ext biolang").raise_error()

    def cell(self, source):
        with capture_output() as captured:
            result = self.shell.run_cell(source)
        return result, captured

    def test_a_cell(self):
        result, _ = self.cell("numbers = [1, 2, 3]")
        result, _ = self.cell("%%biolang --reset -i numbers -o total\nlet total = sum(numbers)\ntable([{n: total}])")
        self.assertEqual(result.result, bl.Table(["n"], [[6]]))
        self.assertEqual(self.shell.user_ns["total"], 6)

    def test_a_line_keeps_its_braces_and_dollars(self):
        self.shell.user_ns["a"] = 9
        result, _ = self.cell('got = %biolang {a: "{a} $a"}')
        result.raise_error()
        self.assertEqual(self.shell.user_ns["got"], {"a": "{a} $a"})

    def test_a_line_in_a_function_sees_its_variables(self):
        self.cell("def f(inner):\n    return get_ipython().run_line_magic('biolang', '-i inner inner + 1')")
        result, _ = self.cell("f(41)")
        self.assertEqual(result.result, 42)

    def test_figures_have_a_picture_and_short_text(self):
        result, captured = self.cell("%%biolang\nprintln(scatter([1], [2]))\nscatter([1, 2], [3, 4])")
        self.assertIn("image/svg+xml", captured.outputs[0].data)
        data, _ = self.shell.display_formatter.format(result.result)
        self.assertTrue(data["image/svg+xml"].startswith("<svg"))
        self.assertLess(len(data["text/plain"]), 60)
        self.assertNotIn("<svg", captured.stdout)

    def test_an_error_is_biolangs_message_alone(self):
        result, captured = self.cell("%%biolang\nlet x = 1\nx + nothing_here")
        self.assertIsInstance(result.error_in_exec, bl.BioLangError)
        self.assertIn("nothing_here", captured.stdout)
        self.assertNotIn("Traceback", captured.stdout)

    def test_unload(self):
        self.cell("%unload_ext biolang")
        self.assertNotIn("biolang", self.shell.magics_manager.magics["cell"])
        self.cell("%load_ext biolang")
        self.assertIn("biolang", self.shell.magics_manager.magics["cell"])


if __name__ == "__main__":
    unittest.main()
