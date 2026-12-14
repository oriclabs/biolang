"""BioLang in Python.

Every BioLang builtin is a function of this module, called with Python
values::

    import biolang as bl

    bl.gc_content(bl.DNA("ATGCGC"))            # 0.6666...
    bl.DNA("ATGC").reverse_complement()        # DNA("GCAT"), a builtin as a method
    bl.mean([1.0, 2.0, 4.5])                   # 2.5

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
import pathlib
import re
import threading
from typing import Any, Callable, Optional

from ._native import Session, Value, builtins as _builtin_names, version
from ._values import DNA, RNA, BioLangError, BioLangWarning, Matrix, Protein, Table

__all__ = [
    "Session", "Value", "DNA", "RNA", "Protein", "Table", "Matrix",
    "BioLangError", "BioLangWarning", "eval", "call", "session", "version",
]
__version__ = version()
"""The engine's version, as ``"1.9.0"``: the same as ``version()``."""

_BUILTINS = frozenset(_builtin_names())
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


def __getattr__(name: str) -> Callable[..., Any]:
    function = _builtin(name)
    if function is None:
        raise AttributeError(f"module 'biolang' has no attribute {name!r}, and BioLang has no builtin of that name")
    return function


def __dir__():
    return sorted(set(globals()) | _BUILTINS)
