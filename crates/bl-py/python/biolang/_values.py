"""Python classes for the BioLang values Python has no type for, and the
conversions from NumPy, pandas, polars and Arrow values."""

from __future__ import annotations

import html
from collections.abc import Mapping, Sequence
from typing import Any, Dict, Iterable, Iterator, List, Optional


class BioLangError(Exception):
    """An error from BioLang. ``kind`` names it: ``NameError``, ``TypeError``,
    ``Interrupted``, or ``ArgumentError`` for a Python value BioLang cannot
    take.

    ::

        try:
            s.eval("undefined_thing + 1")
        except bl.BioLangError as e:
            print(e.kind)      # NameError
    """

    kind: str
    """The error's kind: ``NameError``, ``TypeError``, ``Interrupted``,
    ``ArgumentError``, ``SessionError`` for a closed session..."""

    message: str
    """BioLang's message, also ``str(error)``. One from ``eval`` starts with
    the kind and points into the source, with the line and column."""

    def __init__(self, kind: str, message: str):
        """An error of ``kind`` with ``message``. The package raises these;
        a program rarely makes one."""
        super().__init__(message)
        self.kind = kind
        self.message = message


class BioLangWarning(UserWarning):
    """A warning from BioLang."""


class _Sequence:
    """A biological sequence. ``str()`` gives its letters, and any BioLang
    builtin is a method: ``DNA("ATGC").reverse_complement()`` calls
    ``reverse_complement`` with the sequence as its first argument."""

    __slots__ = ("seq",)

    seq: str
    """The letters: as given, or upper case in a value from BioLang."""

    def __init__(self, seq: Any):
        if isinstance(seq, _Sequence):
            seq = seq.seq
        if not isinstance(seq, str):
            raise TypeError(f"{type(self).__name__}() takes a string, not {type(seq).__name__}")
        self.seq = seq

    def __str__(self) -> str:
        return self.seq

    def __repr__(self) -> str:
        shown = self.seq if len(self.seq) <= 60 else self.seq[:57] + "..."
        return f'{type(self).__name__}("{shown}")'

    def __len__(self) -> int:
        """The number of bases or residues."""
        return len(self.seq)

    def __eq__(self, other: object) -> bool:
        return type(self) is type(other) and self.seq == other.seq  # type: ignore[attr-defined]

    def __hash__(self) -> int:
        return hash((type(self).__name__, self.seq))

    def __getitem__(self, index):
        """A letter or a slice, as a sequence of the same class:
        ``DNA("ATGC")[1:3]`` is ``DNA("TG")``."""
        return type(self)(self.seq[index])

    def __contains__(self, part: object) -> bool:
        """Whether ``part``, a string or a sequence of the same class, is in
        it: ``"TG" in DNA("ATGC")``."""
        letters = self._letters(part)
        return letters is not None and letters in self.seq

    def __add__(self, other: Any):
        """The two joined, as a sequence of the same class:
        ``DNA("ATG") + DNA("C")`` or ``DNA("ATG") + "C"``."""
        letters = self._letters(other)
        return NotImplemented if letters is None else type(self)(self.seq + letters)

    def __radd__(self, other: Any):
        letters = self._letters(other)
        return NotImplemented if letters is None else type(self)(letters + self.seq)

    def _letters(self, other: object) -> Optional[str]:
        if isinstance(other, str):
            return other
        return other.seq if type(other) is type(self) else None  # type: ignore[attr-defined]

    def __getattr__(self, name: str):
        if name.startswith("_"):
            raise AttributeError(name)
        from . import _builtin

        function = _builtin(name)
        if function is None:
            raise AttributeError(f"{type(self).__name__} has no method {name!r}, and BioLang has no builtin of that name")
        return lambda *args, **options: function(self, *args, **options)


class DNA(_Sequence):
    """A DNA sequence. BioLang checks the letters when it receives it."""

    __slots__ = ()


class RNA(_Sequence):
    """An RNA sequence."""

    __slots__ = ()


class Protein(_Sequence):
    """A protein sequence."""

    __slots__ = ()


class Table:
    """A BioLang table: column names and rows of values. Convert with
    ``to_pandas()``, ``to_polars()``, ``to_arrow()`` or ``to_dicts()``; make
    one from those with the ``from_`` class methods, or pass a pandas, polars
    or Arrow table to BioLang directly."""

    __slots__ = ("columns", "rows", "meta")

    columns: List[str]
    """The column names, in order."""

    rows: List[list]
    """The rows, each a list of one value per column."""

    meta: Optional[dict]
    """The table's variable dictionary, or ``None``: variable and value
    labels, user-missing codes and measurement levels, as set by
    ``set_missing``, ``set_var_label`` and the like or read from SPSS, Stata
    and SAS files. It goes back to BioLang with the table, so a later
    ``col_mean`` still leaves out the missing codes. Its form::

        {"dataset_label": str or None,
         "columns": {name: {"label": str or None,
                            "value_labels": {code: label},
                            "missing": [code or {"low": x, "high": y}],
                            "measure": "nominal", "ordinal", "scale" or None}}}

    Entries for columns the table no longer has are ignored."""

    def __init__(self, columns: Iterable[str], rows: Iterable[Iterable[Any]] = (),
                 meta: Optional[dict] = None):
        """A table with ``columns`` and ``rows``, each row one value per
        column, and optionally a variable dictionary ``meta``::

            bl.Table(["gene", "count"], [["TP53", 120], ["MYC", 45]])

        Raises ``ValueError`` if a row has more or fewer values than there are
        columns."""
        self.columns: List[str] = [str(c) for c in columns]
        self.rows: List[list] = [list(r) for r in rows]
        self.meta: Optional[dict] = meta
        for i, row in enumerate(self.rows):
            if len(row) != len(self.columns):
                raise ValueError(f"row {i} has {len(row)} values for {len(self.columns)} columns")

    @classmethod
    def from_dict(cls, data: Mapping[str, Sequence[Any]]) -> "Table":
        """From ``{"gene": [...], "count": [...]}``."""
        columns = list(data)
        lengths = {len(data[c]) for c in columns}
        if len(lengths) > 1:
            raise ValueError("the columns have different lengths")
        return cls(columns, zip(*(data[c] for c in columns)))

    @classmethod
    def from_records(cls, records: Iterable[Mapping[str, Any]]) -> "Table":
        """From ``[{"gene": ..., "count": ...}, ...]``; the first record names the columns."""
        records = list(records)
        columns = list(records[0]) if records else []
        return cls(columns, ([r.get(c) for c in columns] for r in records))

    @classmethod
    def from_pandas(cls, frame) -> "Table":
        """From a pandas DataFrame; missing values (NaN, None, NA) become nil."""
        cleaned = frame.astype(object).where(frame.notna(), None)
        return cls([str(c) for c in frame.columns], cleaned.values.tolist())

    @classmethod
    def from_polars(cls, frame) -> "Table":
        """From a polars DataFrame; nulls become nil."""
        return cls(frame.columns, frame.rows())

    @classmethod
    def from_arrow(cls, table) -> "Table":
        """From a pyarrow Table (or RecordBatch); nulls become nil."""
        names = list(table.column_names)
        columns = [table.column(n).to_pylist() for n in names]
        return cls(names, zip(*columns))

    def to_dicts(self) -> List[dict]:
        """The rows as dicts of column name to value, in order."""
        return [dict(zip(self.columns, row)) for row in self.rows]

    def column(self, name: str) -> list:
        """One column's values, top to bottom. Raises ``ValueError`` if the
        table has no column ``name``."""
        index = self.columns.index(name)
        return [row[index] for row in self.rows]

    def __getitem__(self, name: str) -> list:
        """One column's values, as ``column()`` gives them: ``reads["quality"]``.
        Raises ``KeyError`` if the table has no such column."""
        if not isinstance(name, str):
            raise TypeError("a table is indexed by a column's name; its rows are in .rows")
        if name not in self.columns:
            raise KeyError(f"no column {name!r}; the table has {', '.join(self.columns)}")
        return self.column(name)

    def to_pandas(self):
        """A pandas DataFrame with the same columns; nil is ``None``, or NaN in
        a numeric column. Needs pandas installed."""
        import pandas

        return pandas.DataFrame(self.rows, columns=self.columns)

    def to_polars(self):
        """A polars DataFrame with the same columns; nil is null. Needs
        polars installed."""
        import polars

        return polars.DataFrame(self.rows, schema=self.columns, orient="row")

    def to_arrow(self):
        """A pyarrow Table with the same columns; nil is null. Needs pyarrow
        installed."""
        import pyarrow

        return pyarrow.table({c: self.column(c) for c in self.columns})

    @property
    def shape(self):
        """``(rows, columns)``, as pandas gives it."""
        return (len(self.rows), len(self.columns))

    def __len__(self) -> int:
        """The number of rows."""
        return len(self.rows)

    def __iter__(self) -> Iterator[dict]:
        """The rows, each a dict of column name to value."""
        return iter(self.to_dicts())

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Table) and self.columns == other.columns and self.rows == other.rows

    def __repr__(self) -> str:
        shown = self.rows[:10]
        cells = [self.columns] + [[_short(v) for v in row] for row in shown]
        widths = [max(len(r[i]) for r in cells) for i in range(len(self.columns))]
        lines = ["  ".join(c.ljust(w) for c, w in zip(r, widths)).rstrip() for r in cells]
        more = f"\n... {len(self.rows) - 10} more rows" if len(self.rows) > 10 else ""
        return f"Table {len(self.rows)} x {len(self.columns)}\n" + "\n".join(lines) + more

    def _repr_html_(self) -> str:
        head = "".join(f"<th>{html.escape(c)}</th>" for c in self.columns)
        body = "".join(
            "<tr>" + "".join(f"<td>{html.escape(_short(v))}</td>" for v in row) + "</tr>"
            for row in self.rows[:20]
        )
        more = f"<p>{len(self.rows) - 20} more rows</p>" if len(self.rows) > 20 else ""
        return f"<table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table>{more}"


class Matrix:
    """A BioLang matrix of floats, stored row by row, with optional row and
    column names. ``to_numpy()`` and ``to_pandas()`` convert it; a 2-D NumPy
    array passed to BioLang becomes one."""

    __slots__ = ("nrow", "ncol", "data", "row_names", "col_names", "levels")

    nrow: int
    """The number of rows."""

    ncol: int
    """The number of columns."""

    data: List[float]
    """The values, row by row: ``nrow * ncol`` floats."""

    row_names: Optional[List[str]]
    """The row names, or ``None`` when the rows have none."""

    col_names: Optional[List[str]]
    """The column names, or ``None`` when the columns have none."""

    levels: Optional[Dict[str, List[str]]]
    """Of a design from ``model_matrix()``, the categories of each factor, the
    reference first; ``None`` for any other matrix. ``de_test()`` and the like
    need them for a contrast with ``versus``."""

    def __init__(self, nrow: int, ncol: int, data: Iterable[float],
                 row_names: Optional[List[str]] = None, col_names: Optional[List[str]] = None,
                 levels: Optional[Dict[str, List[str]]] = None):
        """A matrix of ``nrow`` rows and ``ncol`` columns from ``data``, row by
        row, with optional names::

            bl.Matrix(2, 2, [1, 2, 3, 4], col_names=["a", "b"])

        Raises ``ValueError`` if ``data`` does not hold ``nrow * ncol`` values."""
        self.nrow, self.ncol = int(nrow), int(ncol)
        self.data = [float(x) for x in data]
        if len(self.data) != self.nrow * self.ncol:
            raise ValueError(f"{len(self.data)} values do not fill {self.nrow} x {self.ncol}")
        self.row_names = None if row_names is None else [str(n) for n in row_names]
        self.col_names = None if col_names is None else [str(n) for n in col_names]
        self.levels = None if levels is None else {
            str(factor): [str(c) for c in categories] for factor, categories in levels.items()}

    @classmethod
    def from_rows(cls, rows: Sequence[Sequence[float]], row_names=None, col_names=None) -> "Matrix":
        """From a list of rows, each a list of numbers: ``[[1, 2], [3, 4]]``."""
        ncol = len(rows[0]) if rows else 0
        return cls(len(rows), ncol, [x for row in rows for x in row], row_names, col_names)

    @classmethod
    def from_numpy(cls, array, row_names=None, col_names=None) -> "Matrix":
        """From a 2-D NumPy array, as floats. Raises ``ValueError`` for an
        array of another number of dimensions."""
        if array.ndim != 2:
            raise ValueError(f"a matrix is 2-D; this array has {array.ndim} dimensions")
        return cls(array.shape[0], array.shape[1], array.astype(float).ravel(order="C").tolist(),
                   row_names, col_names)

    @classmethod
    def from_pandas(cls, frame) -> "Matrix":
        """From a pandas DataFrame of numbers; its index and columns become
        the row and column names."""
        return cls.from_numpy(frame.to_numpy(dtype=float), [str(i) for i in frame.index],
                              [str(c) for c in frame.columns])

    def rows(self) -> List[List[float]]:
        """The values as a list of rows."""
        return [self.data[i * self.ncol:(i + 1) * self.ncol] for i in range(self.nrow)]

    def to_numpy(self):
        """A 2-D NumPy array of floats (the names are not kept). Needs NumPy
        installed."""
        import numpy

        return numpy.array(self.data, dtype=float).reshape(self.nrow, self.ncol)

    def to_pandas(self):
        """A pandas DataFrame, with the row and column names as its index and
        columns. Needs pandas installed."""
        import pandas

        return pandas.DataFrame(self.rows(), index=self.row_names, columns=self.col_names)

    @property
    def shape(self):
        """``(nrow, ncol)``, as NumPy gives it."""
        return (self.nrow, self.ncol)

    def __getitem__(self, at):
        """The value at a row and a column, both counted from 0:
        ``matrix[1, 0]``."""
        i, j = at
        return self.data[i * self.ncol + j]

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Matrix) and all(
            getattr(self, s) == getattr(other, s) for s in self.__slots__ if s != "levels")

    def __repr__(self) -> str:
        return f"Matrix {self.nrow} x {self.ncol}"

    def _repr_html_(self) -> str:
        wide = min(self.ncol, 12)
        names = self.row_names
        cut = "<th>...</th>" if self.ncol > wide else ""
        head = ("<th></th>" if names else "") + "".join(
            f"<th>{html.escape(c)}</th>"
            for c in (self.col_names or [str(i) for i in range(self.ncol)])[:wide]) + cut
        body = ""
        for i, row in enumerate(self.rows()[:20]):
            name = f"<th>{html.escape(names[i])}</th>" if names else ""
            cells = "".join(f"<td>{v:.6g}</td>" for v in row[:wide])
            body += f"<tr>{name}{cells}{'<td>...</td>' if cut else ''}</tr>"
        return (f"<table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table>"
                f"<p>Matrix {self.nrow} x {self.ncol}</p>")


def _short(value: Any) -> str:
    text = "nil" if value is None else str(value)
    return text if len(text) <= 30 else text[:27] + "..."


def _coerce(obj: Any) -> Any:
    """A value BioLang's converter knows, for one it does not; ``obj`` itself
    when there is none."""
    module = type(obj).__module__.split(".")[0]
    name = type(obj).__name__
    if module == "numpy":
        import numpy

        if isinstance(obj, numpy.generic):
            return obj.item()
        if isinstance(obj, numpy.ndarray):
            return Matrix.from_numpy(obj) if obj.ndim == 2 else obj.tolist()
    if module == "pandas":
        import pandas

        if name == "DataFrame":
            return Table.from_pandas(obj)
        if name in ("Series", "Index") or hasattr(obj, "tolist"):
            return [None if _missing(v, pandas) else v for v in obj.tolist()]
        if _missing(obj, pandas):
            return None
    if module == "polars":
        if name == "DataFrame":
            return Table.from_polars(obj)
        if name == "Series":
            return obj.to_list()
    if module == "pyarrow":
        if name in ("Table", "RecordBatch"):
            return Table.from_arrow(obj)
        if hasattr(obj, "to_pylist"):
            return obj.to_pylist()
    if isinstance(obj, Mapping):
        return dict(obj)
    if isinstance(obj, range):
        return list(obj)
    if isinstance(obj, Sequence) and not isinstance(obj, (bytes, bytearray)):
        return list(obj)
    return obj


def _missing(value: Any, pandas: Any) -> bool:
    """Whether a value from pandas stands for a missing one: NA, NaT or NaN."""
    return value is pandas.NA or value is pandas.NaT or (isinstance(value, float) and value != value)
