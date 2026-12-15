"""BioLang in Python.

Every BioLang builtin is a function of this module, called with Python
values::

    import biolang as bl

    bl.gc_content(bl.DNA("ATGCGC"))            # 0.6666...
    bl.DNA("ATGC").reverse_complement()        # DNA("GCAT"), a builtin as a method
    bl.mean([1.0, 2.0, 4.5])                   # 2.5

The functions of the bundled ``apis`` package (database clients) are
functions of ``bl.apis``, in the same shared session::

    bl.apis.ncbi_gene("TP53")                  # {"id": "7157", "symbol": "TP53", ...}

Those calls share one session. For your own variables and functions, open a
``Session``::

    with bl.Session() as s:
        s["counts"] = pandas_frame             # a pandas, polars or Arrow table
        top = s.eval("counts |> filter(|r| r.count > 100)")
        top.to_pandas()

Errors raise ``BioLangError``; ``.kind`` names the error. Ctrl-C stops a
running call. What BioLang prints goes to ``sys.stdout`` as it is printed.

In Jupyter, ``%load_ext biolang`` adds ``%%biolang`` cells; see
``biolang.jupyter``.
"""

from __future__ import annotations

import ast
import functools
import importlib
import pathlib
import re
import threading
from types import ModuleType
from typing import Any, Callable, Optional, Union

from ._native import Session, Value, builtins as _builtin_names, version
from ._packages import FLAT as _FLAT, PACKAGES as _PACKAGES
from ._values import DNA, RNA, BioLangError, BioLangWarning, Matrix, Protein, Table

__all__ = [
    "Session", "Value", "DNA", "RNA", "Protein", "Table", "Matrix",
    "BioLangError", "BioLangWarning", "eval", "call", "session", "version",
]
__version__ = version()
"""The engine's version, as ``"1.9.0"``: the same as ``version()``."""

# The builtins, and the apis functions that were builtins before 1.10, which
# keep their plain names (bl.ncbi_gene) for compatibility: the engine loads
# the package when one is called by name. bl.apis.ncbi_gene is the documented form.
_BUILTINS = frozenset(_builtin_names()) | _FLAT
_default: Optional[Session] = None
_default_lock = threading.Lock()
_DOCSTRING = re.compile(r'"""(?:[^"\\]|\\.|"(?!""))*"""', re.DOTALL)


def session() -> Session:
    """The session the module-level functions use, opened on first use."""
    global _default
    with _default_lock:
        if _default is None or _default.closed:
            _default = Session()
        return _default


def eval(source: str) -> Any:  # noqa: A001 - BioLang's eval, by name
    """Runs BioLang source in the shared session."""
    return session().eval(source)


def call(function: str, /, *args: Any, **options: Any) -> Any:
    """Calls a builtin by name in the shared session, for names this module
    uses itself (``eval``, ``call``, ``session``, ``version``)."""
    return session().call(function, *args, **options)


# The bundled packages (bl.apis, generated into apis.py) and the session
# each was last imported into, under a private name (__bl_apis) that keeps
# the session's own variables apart. A new shared session imports again.
_imported: dict = {}
_imported_lock = threading.Lock()


def _package_call(package: str, function: str, required: int, *arguments: Any) -> Any:
    """Calls a function of a bundled package in the shared session, after
    importing the package there once; trailing ``None`` arguments past the
    required ones are left off, so the package's defaults hold."""
    current = session()
    with _imported_lock:
        if _imported.get(package) is not current:
            current.eval(f'import "{package}" as __bl_{package}')
            _imported[package] = current
    count = len(arguments)
    while count > required and arguments[count - 1] is None:
        count -= 1
    return current.call(f"__bl_{package}.{function}", *arguments[:count])


@functools.lru_cache(maxsize=None)
def _stubs() -> str:
    """The stub file beside this one, which has each builtin's help."""
    try:
        return pathlib.Path(__file__).with_name("__init__.pyi").read_text(encoding="utf-8")
    except OSError:
        return ""


def _doc(name: str) -> str:
    """What ``help(bl.align)`` and ``bl.align?`` show."""
    stubs = _stubs()
    at = stubs.find(f"\ndef {name}(")
    end = stubs.find("\ndef ", at + 1)
    text = _DOCSTRING.search(stubs, at, end if end >= 0 else len(stubs)) if at >= 0 else None
    if text is None:
        return f"BioLang's {name}(); see https://biolang.dev for what it takes."
    return ast.literal_eval(text.group())


@functools.lru_cache(maxsize=None)
def _builtin(name: str) -> Optional[Callable[..., Any]]:
    if name not in _BUILTINS:
        return None

    def function(*args: Any, **options: Any) -> Any:
        return session().call(name, *args, **options)

    function.__name__ = name
    function.__qualname__ = name
    function.__doc__ = _doc(name)
    return function


def load_ipython_extension(ipython: Any) -> None:
    """What ``%load_ext biolang`` calls: adds ``%%biolang`` cells to a notebook."""
    from .jupyter import load_ipython_extension as load

    load(ipython)


def unload_ipython_extension(ipython: Any) -> None:
    """What ``%unload_ext biolang`` calls."""
    from .jupyter import unload_ipython_extension as unload

    unload(ipython)


def __getattr__(name: str) -> Union[Callable[..., Any], ModuleType]:
    if name in _PACKAGES:
        return importlib.import_module(f".{name}", __name__)
    function = _builtin(name)
    if function is None:
        raise AttributeError(f"module 'biolang' has no attribute {name!r}, and BioLang has no builtin of that name")
    return function


def __dir__():
    return sorted(set(globals()) | _BUILTINS | set(_PACKAGES))
