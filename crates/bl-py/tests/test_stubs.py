"""The stubs editors read (biolang/__init__.pyi) list the builtins the
module offers: none it lacks, and none of its own left out."""

import ast
import keyword
import pathlib
import unittest

import biolang


class StubsMatchTheModule(unittest.TestCase):
    def setUp(self):
        stub = pathlib.Path(biolang.__file__).with_name("__init__.pyi")
        self.assertTrue(stub.is_file(), f"no stubs beside the module: {stub}")
        tree = ast.parse(stub.read_text(encoding="utf-8"))
        self.listed = {node.name for node in tree.body if isinstance(node, ast.FunctionDef)}
        self.own = {"session", "eval", "call", "__getattr__", "_package_admin", "_package_call",
                    "use", "register_package"}

    def test_every_listed_builtin_exists(self):
        missing = sorted(self.listed - self.own - biolang._BUILTINS)
        self.assertEqual(missing, [], "the stubs list builtins the module does not have")

    def test_every_builtin_is_listed(self):
        # Names Python cannot spell as `biolang.name` (`assert`) are left out.
        reachable = {name for name in biolang._BUILTINS if name.isidentifier() and not keyword.iskeyword(name)}
        module_names = {"Session", "Value", "DNA", "RNA", "Protein", "Table", "Matrix",
                        "BioLangError", "BioLangWarning", "eval", "call", "session", "version",
                        "use", "register_package", "Package"}
        unlisted = sorted(reachable - self.listed - module_names)
        self.assertEqual(unlisted, [], "builtins the stubs leave out; run scripts/generate-python-stubs.mjs")


if __name__ == "__main__":
    unittest.main()
