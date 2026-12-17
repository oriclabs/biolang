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

Any other BioLang package, installed (``bl install pgx``) or registered from
a bundle (``bl.register_package(bundle)``), is used the same way::

    pgx = bl.use("pgx")
    pgx.star_alleles(calls)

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
import json
import pathlib
import re
import threading
import weakref
from types import ModuleType
from typing import Any, Callable, Optional, Union

from ._native import Session, Value, builtins as _builtin_names, version
from ._packages import FLAT as _FLAT, PACKAGES as _PACKAGES
from ._values import DNA, RNA, BioLangError, BioLangWarning, Matrix, Protein, Table

__all__ = [
    "Session", "Value", "DNA", "RNA", "Protein", "Table", "Matrix",
    "BioLangError", "BioLangWarning", "eval", "call", "session", "version",
    "use", "register_package", "Package",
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


# Packages and the sessions each was imported into, under a private name
# (__bl_apis) that keeps the session's own variables apart. A session that
# has not seen the package imports it on first use: a new shared session too.
# The bundles registered through bl.register_package are kept, so a new
# shared session has them as well.
_imported: "weakref.WeakKeyDictionary[Session, set]" = weakref.WeakKeyDictionary()
_imported_lock = threading.Lock()
_bundles: dict = {}
_PACKAGE_NAME = re.compile(r"[a-z][a-z0-9_-]{0,63}")


def _alias(package: str) -> str:
    """The private name a package is imported under: ``_`` doubled and ``-``
    written ``_h``, so no two package names share one (``a-b`` and ``a_b`` did)."""
    return "__bl_" + package.replace("_", "__").replace("-", "_h")


def _import(package: str, where: Session) -> str:
    """Imports the package into the session once; its private name."""
    with _imported_lock:
        done = _imported.setdefault(where, set())
        if package not in done:
            if where is _default and package in _bundles:
                where.register_package(_bundles[package])
            where.eval(f'import "{package}" as {_alias(package)}')
            done.add(package)
    return _alias(package)


def _package_call(package: str, function: str, required: int, *arguments: Any) -> Any:
    """Calls a function of a package in the shared session, after importing
    the package there once; trailing ``None`` arguments past the required
    ones are left off, so the package's defaults hold."""
    current = session()
    alias = _import(package, current)
    count = len(arguments)
    while count > required and arguments[count - 1] is None:
        count -= 1
    return current.call(f"{alias}.{function}", *arguments[:count])


def _package_admin(builtin: str, package: str, *arguments: Any) -> Any:
    """package_update or package_version for a package, as the shared
    session's own call: installing is not limited by what the package's own
    code may do. A trailing ``None`` is left off."""
    present = [argument for argument in arguments if argument is not None]
    return session().call(builtin, package, *present)


class Package:
    """A BioLang package's functions, as methods: ``bl.use("pgx").star(calls)``.

    Calls run in the shared session, or in the session given to ``use``.
    Keyword arguments are the record of options a function takes last, as
    with builtins. ``dir()`` lists the package's functions."""

    def __init__(self, name: str, where: Optional[Session]) -> None:
        self._name = name
        self._session = where

    def _where(self) -> Session:
        return self._session if self._session is not None else session()

    def __getattr__(self, function: str) -> Callable[..., Any]:
        if function.startswith("_"):
            raise AttributeError(function)
        where = self._where()
        alias = _import(self._name, where)
        if function not in self._functions(where, alias):
            raise AttributeError(f"the BioLang package {self._name!r} has no function {function!r}")

        def call(*args: Any, **options: Any) -> Any:
            return where.call(f"{alias}.{function}", *args, **options)

        call.__name__ = function
        call.__qualname__ = f"{self._name}.{function}"
        return call

    @staticmethod
    def _functions(where: Session, alias: str) -> list:
        return list(where.eval(f'{alias} |> keys() |> filter(|k| type({alias}[k]) == "Function")'))

    def __dir__(self) -> list:
        where = self._where()
        return sorted(self._functions(where, _import(self._name, where)))

    def __repr__(self) -> str:
        return f"<BioLang package {self._name!r}>"


def use(name: str, session: Optional[Session] = None) -> Package:  # noqa: F811 - the parameter shadows session()
    """A BioLang package, its functions as methods: an installed package
    (``bl install pgx``), one in ``./packages``, a bundled one (``apis``) or
    one registered with ``register_package``. It is imported the first time
    one of its functions is called. Calls run in the shared session, or in
    ``session``."""
    if not isinstance(name, str) or not _PACKAGE_NAME.fullmatch(name):
        raise ValueError(f"{name!r} is not a package name: lowercase letters, digits, '_' and '-', starting with a letter")
    return Package(name, session)


def register_package(bundle: Union[str, dict], session: Optional[Session] = None) -> str:  # noqa: F811
    """Registers a package bundle (JSON text or a dict) so that ``use`` and
    ``import`` find it by name, for hosts without a packages folder. Its code
    runs with only the capabilities it declares. Into the shared session
    unless ``session`` is given; the shared session keeps it if it is
    reopened. Returns the package's name."""
    text = bundle if isinstance(bundle, str) else json.dumps(bundle)
    shared = session is None
    where = globals()["session"]() if shared else session
    name = where.register_package(text)
    with _imported_lock:
        if shared:
            _bundles[name] = text
        # Registering again replaces the code: import it afresh.
        _imported.get(where, set()).discard(name)
    return name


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
