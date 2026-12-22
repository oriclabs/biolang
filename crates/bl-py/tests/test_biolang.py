"""The parts of the Python package the shared cases do not reach."""

import contextlib
import io
import math
import threading
import time
import unittest
import warnings

import biolang as bl

try:
    import numpy
except ImportError:  # pragma: no cover
    numpy = None
try:
    import pandas
except ImportError:  # pragma: no cover
    pandas = None


class ModuleFunctions(unittest.TestCase):
    def test_builtins_are_module_functions(self):
        self.assertAlmostEqual(bl.gc_content(bl.DNA("GGCA")), 0.75)
        self.assertEqual(bl.mean([1.0, 2.0, 4.5]), 2.5)
        self.assertIn("gc_content", dir(bl))

    def test_a_builtin_is_a_method_of_a_sequence(self):
        self.assertEqual(bl.DNA("AACG").reverse_complement(), bl.DNA("CGTT"))
        with self.assertRaises(AttributeError):
            bl.DNA("A").no_such_builtin

    def test_sequences_join_and_are_searched(self):
        self.assertEqual(bl.DNA("ATG") + bl.DNA("C"), bl.DNA("ATGC"))
        self.assertEqual("GG" + bl.DNA("ATG") + "C", bl.DNA("GGATGC"))
        self.assertIn("TG", bl.DNA("ATGC"))
        self.assertIn(bl.DNA("TG"), bl.DNA("ATGC"))
        self.assertNotIn("GT", bl.DNA("ATGC"))
        with self.assertRaises(TypeError):
            bl.DNA("ATG") + bl.RNA("AUG")

    def test_keyword_arguments_are_the_options_record(self):
        placed = bl.align("ACGTACGT", "ACGTTACGT", "global", 2, -1, -2, -5)
        self.assertEqual(bl.align("ACGTACGT", "ACGTTACGT", gap_open=-5), placed)
        self.assertEqual(bl.call("align", "ACGTACGT", "ACGTTACGT", gap_open=-5), placed)
        self.assertEqual(bl.DNA("ACGTACGT").align("ACGTTACGT", gap_open=-5), placed)
        self.assertEqual(bl.gc_content(bl.DNA("GCNN"), ambiguous="count"), 0.5)
        with self.assertRaises(bl.BioLangError) as caught:
            bl.align("ACGT", "ACG", gap_opn=-5)
        self.assertIn("gap_opn", str(caught.exception))

    def test_an_option_may_be_called_function(self):
        # It goes to the builtin, which says that it does not know it.
        with self.assertRaisesRegex(bl.BioLangError, "function"):
            bl.align("ACGT", "ACGA", function=1)
        with self.assertRaisesRegex(bl.BioLangError, "function"):
            bl.call("align", "ACGT", "ACGA", function=1)

    def test_help_is_the_builtins_own(self):
        self.assertIn("align(seq1, seq2", bl.align.__doc__)
        self.assertIn('"blosum62"', bl.align.__doc__)

    def test_a_list_of_sequences_gives_a_list(self):
        self.assertEqual(bl.gc_content([bl.DNA("GC"), bl.DNA("AT")]), [1.0, 0.0])

    def test_an_unknown_name_is_an_attribute_error(self):
        with self.assertRaises(AttributeError):
            bl.no_such_builtin
        self.assertFalse(hasattr(bl, "no_such_builtin"))

    def test_version(self):
        self.assertEqual(bl.__version__, bl.version())
        self.assertRegex(bl.__version__, r"^\d+\.\d+\.\d+")


class Values(unittest.TestCase):
    def setUp(self):
        self.session = bl.Session()

    def tearDown(self):
        self.session.close()

    def round_trip(self, value):
        self.session["x"] = value
        return self.session["x"]

    def test_plain_values_keep_their_types(self):
        for value in [None, True, False, 0, -7, 2**62, 1.5, 3.0, "TP53", [1, "a", None],
                      {"gene": "TP53", "hits": [1, 2]}, (1, "a"), {"s1", "s2"}]:
            got = self.round_trip(value)
            self.assertEqual(got, value)
            self.assertIs(type(got), type(value))

    def test_floats_that_json_cannot_hold(self):
        self.assertTrue(math.isnan(self.round_trip(float("nan"))))
        self.assertEqual(self.round_trip(float("-inf")), float("-inf"))

    def test_an_int_too_large_for_64_bits_is_refused(self):
        with self.assertRaises(bl.BioLangError) as caught:
            self.session["x"] = 2**70
        self.assertEqual(caught.exception.kind, "ArgumentError")

    def test_a_list_that_contains_itself_is_refused(self):
        loop = []
        loop.append(loop)
        with self.assertRaises(bl.BioLangError) as caught:
            self.session["x"] = loop
        self.assertIn("contain itself", caught.exception.message)

    def test_record_keys_are_strings(self):
        with self.assertRaises(bl.BioLangError):
            self.session["x"] = {1: "a"}

    def test_a_python_function_is_refused_with_a_way_forward(self):
        with self.assertRaises(bl.BioLangError) as caught:
            self.session.call("map", [1, 2], lambda x: x)
        self.assertIn("session.eval", caught.exception.message)

    def test_sequences_are_checked_and_uppercased(self):
        self.assertEqual(self.round_trip(bl.DNA("acgt")), bl.DNA("ACGT"))
        with self.assertRaises(bl.BioLangError) as caught:
            self.session["x"] = bl.DNA("ACGZ")
        self.assertIn("'Z'", caught.exception.message)

    def test_a_table_is_indexed_by_column(self):
        table = bl.Table(["gene", "n"], [["TP53", 1], ["MYC", 2]])
        self.assertEqual(table["n"], [1, 2])
        with self.assertRaisesRegex(KeyError, "no column 'count'; the table has gene, n"):
            table["count"]
        with self.assertRaises(TypeError):
            table[0]
        self.assertEqual(bl.read_fasta(">a\nACGT\n")["seq"], [bl.DNA("ACGT")])

    def test_a_table_round_trips(self):
        table = bl.Table(["gene", "n"], [["TP53", 1], ["MYC", None]])
        self.assertEqual(self.round_trip(table), table)
        self.assertEqual(bl.Table.from_dict({"a": [1, 2]}).rows, [[1], [2]])

    def test_a_matrix_keeps_its_names(self):
        matrix = bl.Matrix(2, 2, [1.0, 2.0, 3.0, float("nan")], ["r1", "r2"], ["c1", "c2"])
        got = self.round_trip(matrix)
        self.assertEqual((got.nrow, got.row_names, got.col_names), (2, ["r1", "r2"], ["c1", "c2"]))
        self.assertEqual(got.data[:3], [1.0, 2.0, 3.0])
        self.assertTrue(math.isnan(got[1, 1]))

    def test_values_python_has_no_type_for_are_held(self):
        held = self.session.eval("1..4")
        self.assertIsInstance(held, bl.Value)
        self.assertEqual(held.type, "Range")
        self.assertEqual(self.session.call("len", held), 3)

    def test_a_held_values_fields_are_attributes(self):
        variant = self.session.eval('variant("chr1", 100, "A", "G")')
        self.assertEqual((variant.chrom, variant.pos, variant.is_snp), ("chr1", 100, True))
        self.assertIn("pos", dir(variant))
        record = variant.to_dict()
        self.assertEqual(record["ref"], "A")
        self.assertEqual(record, self.session.call("to_record", variant))
        with self.assertRaises(AttributeError):
            variant.no_such_field
        read = self.session.eval(
            'aligned_read({qname: "q", flag: 16, rname: "c", pos: 5, mapq: 9, cigar: "4M", '
            'rnext: "*", pnext: 0, tlen: 0, seq: "ACGT", qual: "*"})'
        )
        self.assertTrue(read.is_reverse)
        self.assertEqual(read.end_pos, 8)
        self.assertEqual(read.interval.start, 4)
        with self.assertRaises(TypeError):
            self.session.eval("|x| x").to_dict()

    def test_a_stream_is_a_python_iterator(self):
        stream = self.session.eval("to_stream([1, 2, 3]) |> map(|x| x * 10)")
        self.assertEqual(list(stream), [10, 20, 30])
        self.assertEqual(list(stream), [])
        self.assertEqual(next(iter(self.session.eval("to_stream([7])"))), 7)
        with self.assertRaises(TypeError):
            iter(self.session.eval("1..4"))

    def test_a_function_value_can_be_called(self):
        double = self.session.eval("|x| x * 2")
        self.assertEqual(self.session.call(double, 21), 42)
        self.assertEqual(self.session.call(self.session.eval("upper"), "ab"), "AB")
        with self.assertRaises(bl.BioLangError) as raised:
            self.session.call(self.session.eval("1..4"), 1)
        self.assertEqual(raised.exception.kind, "ArgumentError")

    @unittest.skipIf(numpy is None, "numpy is not installed")
    def test_numpy_values(self):
        self.assertIs(type(self.round_trip(numpy.int64(5))), int)
        self.assertEqual(self.round_trip(numpy.array([1.5, 2.5])), [1.5, 2.5])
        got = self.round_trip(numpy.arange(6.0).reshape(2, 3))
        self.assertIsInstance(got, bl.Matrix)
        self.assertEqual(got.to_numpy().tolist(), [[0, 1, 2], [3, 4, 5]])

    @unittest.skipIf(pandas is None, "pandas is not installed")
    def test_a_pandas_frame_is_a_table_and_missing_is_nil(self):
        frame = pandas.DataFrame({"gene": ["TP53", "MYC"], "score": [0.5, float("nan")]})
        self.session["df"] = frame
        self.assertIsNone(self.session.eval('df |> filter(|r| r.gene == "MYC") |> map(|r| r.score) |> first()'))
        back = self.session["df"].to_pandas()
        self.assertEqual(list(back.columns), ["gene", "score"])
        self.assertEqual(back["gene"].tolist(), ["TP53", "MYC"])


class Sessions(unittest.TestCase):
    def test_sessions_are_separate_and_keep_their_variables(self):
        with bl.Session() as a, bl.Session() as b:
            a.eval("let x = 1")
            self.assertEqual(a.eval("x + 1"), 2)
            with self.assertRaises(bl.BioLangError) as caught:
                b.eval("x")
            self.assertEqual(caught.exception.kind, "NameError")

    def test_printing_goes_to_sys_stdout(self):
        with bl.Session() as s, contextlib.redirect_stdout(io.StringIO()) as out:
            s.eval('println("hello")\nprint(1)')
        self.assertEqual(out.getvalue(), "hello\n1")

    def test_warnings_are_python_warnings(self):
        with bl.Session() as s, warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            # Chromosomes named chr1 on one side and 1 on the other overlap nothing.
            s.eval("""
                let a = table({chrom: ["chr1"], start: [0], end: [10]})
                let b = table({chrom: ["1"], start: [0], end: [10]})
                bed_intersect(a, b)
            """)
        self.assertTrue(any(issubclass(w.category, bl.BioLangWarning) and "chr" in str(w.message)
                            for w in caught), [str(w.message) for w in caught])

    def test_a_closed_session_is_an_error(self):
        s = bl.Session()
        s.close()
        s.close()
        self.assertTrue(s.closed)
        with self.assertRaises(bl.BioLangError) as caught:
            s.eval("1")
        self.assertEqual(caught.exception.kind, "SessionError")

    def test_deep_recursion_is_an_error_not_a_crash(self):
        with bl.Session() as s:
            s.eval("fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }")
            self.assertEqual(s.eval("depth(590)"), 590)
            with self.assertRaises(bl.BioLangError) as caught:
                s.eval("depth(100000)")
            self.assertEqual(caught.exception.kind, "RecursionLimit")

    def test_work_too_large_for_memory_is_an_error_not_a_crash(self):
        with bl.Session() as s:
            with self.assertRaises(bl.BioLangError) as caught:
                s.eval("zeros(100000000, 100000000)")
            self.assertEqual(caught.exception.kind, "MemoryError")
            self.assertEqual(s.eval("1 + 1"), 2)

    def test_another_thread_can_interrupt_a_call(self):
        with bl.Session() as s:
            timer = threading.Timer(0.3, s.interrupt)
            timer.start()
            started = time.monotonic()
            with self.assertRaises(bl.BioLangError) as caught:
                s.eval("let n = 0\nwhile true { n = n + 1 }")
            self.assertEqual(caught.exception.kind, "Interrupted")
            self.assertLess(time.monotonic() - started, 10)
            self.assertEqual(s.eval("1 + 1"), 2)

    def test_ctrl_c_stops_a_call_and_the_session_goes_on(self):
        import _thread

        with bl.Session() as s:
            timer = threading.Timer(0.3, _thread.interrupt_main)
            timer.start()
            with self.assertRaises(KeyboardInterrupt):
                s.eval("let n = 0\nwhile true { n = n + 1 }")
            self.assertEqual(s.eval("1 + 1"), 2)

    def test_threads_sharing_a_session_take_turns(self):
        with bl.Session() as s:
            s.eval("let counter = 0")

            def bump():
                for _ in range(25):
                    s.eval("counter = counter + 1")

            threads = [threading.Thread(target=bump) for _ in range(8)]
            for t in threads:
                t.start()
            for t in threads:
                t.join()
            self.assertEqual(s.eval("counter"), 200)



def _bundle(name, source, capabilities=None, **modules):
    bundle = {"schema": 1, "name": name, "version": "0.1.0", "modules": {name: source}}
    bundle["modules"].update({f"{name}/{key}": text for key, text in modules.items()})
    if capabilities is not None:
        bundle["capabilities"] = capabilities
    return bundle


class Packages(unittest.TestCase):
    def test_a_registered_package_is_used_by_name(self):
        with bl.Session() as s:
            source = 'import "py_calc/src/half" as h\nfn twice(x) { h.dbl(x) }\nfn option(x, o) { o.k }\n'
            name = bl.register_package(_bundle("py_calc", source, **{"src/half": "fn dbl(x) { x * 2 }\n"}), session=s)
            self.assertEqual(name, "py_calc")
            calc = bl.use("py_calc", session=s)
            self.assertEqual(calc.twice(21), 42)
            self.assertEqual(calc.option(1, k=5), 5)
            self.assertEqual(dir(calc), ["option", "twice"])
            with self.assertRaises(AttributeError):
                calc.missing

    def test_a_package_runs_within_what_it_declares(self):
        with bl.Session() as s:
            bl.register_package(_bundle("py_reader", "fn peek(p) { read_text(p) }\n", []), session=s)
            with self.assertRaises(bl.BioLangError) as caught:
                bl.use("py_reader", session=s).peek(__file__)
            self.assertEqual(caught.exception.kind, "PermissionDenied")

    def test_registering_again_replaces_the_code(self):
        with bl.Session() as s:
            bl.register_package(_bundle("py_again", "fn v() { 1 }\n"), session=s)
            again = bl.use("py_again", session=s)
            self.assertEqual(again.v(), 1)
            bl.register_package(_bundle("py_again", "fn v() { 2 }\n"), session=s)
            self.assertEqual(again.v(), 2)

    def test_the_shared_session_keeps_registered_bundles_when_reopened(self):
        bl.register_package(_bundle("py_kept", "fn v() { 3 }\n"))
        kept = bl.use("py_kept")
        self.assertEqual(kept.v(), 3)
        bl.session().close()
        self.assertEqual(kept.v(), 3)

    def test_a_bundle_for_a_newer_biolang_or_a_bad_name_is_refused(self):
        newer = _bundle("py_newer", "fn v() { 1 }\n")
        newer["biolang"] = ">=99"
        with self.assertRaises(bl.BioLangError) as caught:
            bl.register_package(newer)
        self.assertEqual(caught.exception.kind, "PackageError")
        with self.assertRaises(ValueError):
            bl.use('apis" as x\nprint("y')

    def test_apis_is_a_package_like_any_other(self):
        self.assertIn("ncbi_gene", dir(bl.use("apis")))


if __name__ == "__main__":
    unittest.main()
