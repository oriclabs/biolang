"""Python classes for the BioLang values Python has no type for, and the
conversions from NumPy, pandas, polars and Arrow values."""

from __future__ import annotations

import html
from collections.abc import Mapping, Sequence
from typing import Any, Iterable, Iterator, List, Optional


class BioLangError(Exception):
    """An error from BioLang. ``kind`` names it: ``NameError``, ``TypeError``,
    ``Interrupted``, or ``ArgumentError`` for a Python value BioLang cannot
    take."""

    def __init__(self, kind: str, message: str):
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
        return len(self.seq)

    def __eq__(self, other: object) -> bool:
        return type(self) is type(other) and self.seq == other.seq  # type: ignore[attr-defined]

    def __hash__(self) -> int:
        return hash((type(self).__name__, self.seq))

    def __getitem__(self, index):
        return type(self)(self.seq[index])

    def __getattr__(self, name: str):
        if name.startswith("_"):
            raise AttributeError(name)
        from . import _builtin

        function = _builtin(name)
        if function is None:
            raise AttributeError(f"{type(self).__name__} has no method {name!r}, and BioLang has no builtin of that name")
        return lambda *args: function(self, *args)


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

    __slots__ = ("columns", "rows")

    def __init__(self, columns: Iterable[str], rows: Iterable[Iterable[Any]] = ()):
        self.columns: List[str] = [str(c) for c in columns]
        self.rows: List[list] = [list(r) for r in rows]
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
        return cls(frame.columns, frame.rows())

    @classmethod
    def from_arrow(cls, table) -> "Table":
        names = list(table.column_names)
        columns = [table.column(n).to_pylist() for n in names]
        return cls(names, zip(*columns))

    def to_dicts(self) -> List[dict]:
        return [dict(zip(self.columns, row)) for row in self.rows]

    def column(self, name: str) -> list:
        index = self.columns.index(name)
        return [row[index] for row in self.rows]

    def to_pandas(self):
        import pandas

        return pandas.DataFrame(self.rows, columns=self.columns)

    def to_polars(self):
        import polars

        return polars.DataFrame(self.rows, schema=self.columns, orient="row")

    def to_arrow(self):
        import pyarrow

        return pyarrow.table({c: self.column(c) for c in self.columns})

    @property
    def shape(self):
        return (len(self.rows), len(self.columns))

    def __len__(self) -> int:
        return len(self.rows)

    def __iter__(self) -> Iterator[dict]:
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

    __slots__ = ("nrow", "ncol", "data", "row_names", "col_names")

    def __init__(self, nrow: int, ncol: int, data: Iterable[float],
                 row_names: Optional[List[str]] = None, col_names: Optional[List[str]] = None):
        self.nrow, self.ncol = int(nrow), int(ncol)
        self.data = [float(x) for x in data]
        if len(self.data) != self.nrow * self.ncol:
            raise ValueError(f"{len(self.data)} values do not fill {self.nrow} x {self.ncol}")
        self.row_names = None if row_names is None else [str(n) for n in row_names]
        self.col_names = None if col_names is None else [str(n) for n in col_names]

    @classmethod
    def from_rows(cls, rows: Sequence[Sequence[float]], row_names=None, col_names=None) -> "Matrix":
        ncol = len(rows[0]) if rows else 0
        return cls(len(rows), ncol, [x for row in rows for x in row], row_names, col_names)

    @classmethod
    def from_numpy(cls, array, row_names=None, col_names=None) -> "Matrix":
        if array.ndim != 2:
            raise ValueError(f"a matrix is 2-D; this array has {array.ndim} dimensions")
        return cls(array.shape[0], array.shape[1], array.astype(float).ravel(order="C").tolist(),
                   row_names, col_names)

    @classmethod
    def from_pandas(cls, frame) -> "Matrix":
        return cls.from_numpy(frame.to_numpy(dtype=float), [str(i) for i in frame.index],
                              [str(c) for c in frame.columns])

    def rows(self) -> List[List[float]]:
        return [self.data[i * self.ncol:(i + 1) * self.ncol] for i in range(self.nrow)]

    def to_numpy(self):
        import numpy

        return numpy.array(self.data, dtype=float).reshape(self.nrow, self.ncol)

    def to_pandas(self):
        import pandas

        return pandas.DataFrame(self.rows(), index=self.row_names, columns=self.col_names)

    @property
    def shape(self):
        return (self.nrow, self.ncol)

    def __getitem__(self, at):
        i, j = at
        return self.data[i * self.ncol + j]

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Matrix) and all(
            getattr(self, s) == getattr(other, s) for s in self.__slots__)

    def __repr__(self) -> str:
        return f"Matrix {self.nrow} x {self.ncol}"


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
