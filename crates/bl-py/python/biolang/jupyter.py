"""BioLang cells in Jupyter and IPython.

::

    %load_ext biolang

    %%biolang -i counts -o top
    let top = counts |> filter(|r| r.count > 100)
    top

The cell's last value is its output: a table as a table, a figure as a
picture. ``-i`` gives the cell Python variables, ``-o`` makes its variables
Python ones. Cells share a session with each other and with ``bl.eval``, so
what one defines the next can use. ``%biolang`` runs one line and gives its
value to Python: ``n = %biolang nrow(top)``.

This module needs nothing from IPython until a cell runs, and the rest of the
package never imports it.
"""

from __future__ import annotations

import contextlib
import re
import sys
from typing import Any, Callable, List, NoReturn, Optional, Tuple

from . import _values

__all__ = ["Figure", "load_ipython_extension", "unload_ipython_extension"]


class Figure(str):
    """A figure BioLang drew: its SVG text, which a notebook shows as a
    picture. It is a ``str``, so ``open(...).write(figure)`` saves it, and
    BioLang takes it back, as in ``bl.save_png(figure, "figure.png")``."""

    __slots__ = ()

    def _repr_svg_(self) -> str:
        return str(self)

    def __repr__(self) -> str:
        return f"<BioLang figure, {len(self):,} characters of SVG>"

    def _repr_pretty_(self, printer: Any, cycle: bool) -> None:
        # Without this IPython would show the text of a str subclass.
        printer.text(repr(self))


def _shown(value: Any) -> Any:
    """``value``, or a Figure when it is the text of one."""
    if type(value) is str and _is_svg(value):
        return Figure(value.strip())
    return value


def _is_svg(text: str) -> bool:
    text = text.strip()
    return text.startswith("<svg") and text.endswith("</svg>")


class _Output:
    """``sys.stdout`` while a cell runs: a figure that is printed is shown.
    BioLang writes each printed line whole, so it arrives in one piece."""

    def __init__(self, stdout: Any, show: Callable[[Any], None]):
        self._stdout = stdout
        self._show = show

    def write(self, text: str) -> int:
        if _is_svg(text):
            self._stdout.flush()
            self._show(_shown(text))
            return len(text)
        return self._stdout.write(text)

    def __getattr__(self, name: str) -> Any:
        return getattr(self._stdout, name)


_OPTION = re.compile(r"\s*(?:(?P<reset>--reset)|(?P<option>-i|--in|-o|--out)(?:\s+|=)(?P<names>\S+))(?=\s|$)")
_ASKS = re.compile(r"\s*(-i|--in|-o|--out|--reset)(?=[\s=]|$)")
_IN = re.compile(r"([A-Za-z_]\w*)(?:=([A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*))?", re.ASCII)
_OUT = re.compile(r"[A-Za-z_]\w*", re.ASCII)


def _options(line: str) -> Tuple[List[Tuple[str, str]], List[str], bool, str]:
    """What a magic's line asks for, ``(inputs, outputs, reset, rest)``: each
    input a BioLang name and the Python one it comes from."""
    inputs: List[Tuple[str, str]] = []
    outputs: List[str] = []
    reset = False
    while True:
        found = _OPTION.match(line)
        if found is None:
            break
        line = line[found.end():]
        if found["reset"]:
            reset = True
            continue
        for name in filter(None, found["names"].split(",")):
            if found["option"] in ("-i", "--in"):
                given = _IN.fullmatch(name)
                if given is None:
                    _usage(f"-i takes names of Python variables, or name=variable; {name!r} is neither")
                inputs.append((given[1], given[2] or given[1]))
            elif _OUT.fullmatch(name):
                outputs.append(name)
            else:
                _usage(f"-o takes names of BioLang variables, and {name!r} is not one")
    asks = _ASKS.match(line)
    if asks:
        _usage(f"{asks[1]} needs names after it, separated by commas without spaces")
    return inputs, outputs, reset, line.strip()


def _usage(message: str) -> NoReturn:
    """An error in how the magic was used, which IPython shows in one line."""
    try:
        from IPython.core.error import UsageError
    except ImportError:
        raise ValueError(message) from None
    raise UsageError(message)


def _look_up(path: str, *namespaces: Optional[dict]) -> Any:
    """The Python value of ``name`` or ``name.attribute``."""
    name, *attributes = path.split(".")
    for namespace in namespaces:
        if namespace is not None and name in namespace:
            value = namespace[name]
            break
    else:
        _usage(f"there is no Python variable {name!r} to give to BioLang")
    for attribute in attributes:
        value = getattr(value, attribute)
    return value


def _display(value: Any) -> None:
    from IPython.display import display

    display(value)


def _magic(shell: Any, show: Callable[[Any], None] = _display) -> Callable[..., Any]:
    """The function behind ``%biolang`` and ``%%biolang`` in ``shell``."""

    def biolang(line: str, cell: Optional[str] = None, local_ns: Optional[dict] = None) -> Any:
        """Run BioLang.

        ::

            %%biolang [-i NAMES] [-o NAMES] [--reset]
            code

            %biolang [-i NAMES] [-o NAMES] [--reset] code

        The value of the last expression is the output: a table is shown as a
        table, a figure as a picture.

        -i, --in    Python variables to give to BioLang, separated by commas:
                    -i counts,samples. name=variable gives one another name,
                    and takes an attribute: -i genes=adata.var
        -o, --out   BioLang variables to make Python ones afterwards.
        --reset     Start a new session first, with nothing defined.

        Cells share the session of biolang.session() and biolang.eval().
        """
        import biolang as bl

        inputs, outputs, reset, rest = _options(line)
        if cell is None:
            code = rest
        elif rest:
            _usage(f"%%biolang takes only options on its first line; BioLang code such as {rest!r} goes below it")
        else:
            code = cell
        # Looked up first, so that a wrong name changes nothing.
        given = [(name, _look_up(path, local_ns, shell.user_ns)) for name, path in inputs]
        if reset:
            bl.session().close()
        session = bl.session()
        try:
            for name, value in given:
                session[name] = value
            with contextlib.redirect_stdout(_Output(sys.stdout, show)):
                value = session.eval(code) if code.strip() else None
            results = {name: _shown(session[name]) for name in outputs}
        except _values.BioLangError as error:
            # BioLang's message says where in the cell it went wrong. The
            # Python calls in between say nothing, so IPython is told to
            # leave them out.
            text = str(error)
            heading = "" if text.startswith(error.kind) else f"{error.kind}: "
            error._render_traceback_ = lambda: (heading + text).splitlines()  # type: ignore[attr-defined]
            raise
        shell.user_ns.update(results)
        return _shown(value)

    # Read by IPython: the line is not searched for {python} and $python, which
    # would change BioLang's records, and variables of a function are found.
    biolang._ipython_magic_no_var_expand = True  # type: ignore[attr-defined]
    biolang.needs_local_scope = True  # type: ignore[attr-defined]
    return biolang


def load_ipython_extension(ipython: Any) -> None:
    """What ``%load_ext biolang`` calls: adds ``%biolang`` and ``%%biolang``."""
    ipython.register_magic_function(_magic(ipython), magic_kind="line_cell", magic_name="biolang")


def unload_ipython_extension(ipython: Any) -> None:
    """What ``%unload_ext biolang`` calls: takes the magics away. The session
    and its variables stay."""
    for kind in ("line", "cell"):
        ipython.magics_manager.magics[kind].pop("biolang", None)
