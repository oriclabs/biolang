// BioLang values in Dart, and the wire format they cross the C interface in
// (crates/bl-ffi/src/wire.rs describes it).

import 'dart:convert';

/// An error from BioLang. [kind] names it: `NameError`, `TypeError`,
/// `Interrupted`, or `ArgumentError` for a value BioLang cannot take.
class BioLangException implements Exception {
  /// An error of [kind] with [message], and what the call printed before it
  /// ([output]). The package throws these; a program rarely makes one.
  BioLangException(this.kind, this.message, [this.output = '']);

  /// The error's kind: `NameError`, `TypeError`, `Interrupted`,
  /// `ArgumentError`, `SessionError` for a closed session, or
  /// `ReturnTypeError` when a typed builtin method got a value of another
  /// type.
  final String kind;

  /// BioLang's message. One from [Session.eval] starts with the kind and
  /// points into the source, with the line and column.
  final String message;

  /// What the call printed before it failed.
  final String output;

  @override
  // A message from eval already starts with its kind and points into the
  // source, so the kind is not given twice.
  String toString() => message.startsWith('$kind:')
      ? 'BioLangException: $message'
      : 'BioLangException($kind): $message';
}

abstract class _Sequence {
  const _Sequence(this.seq);

  /// The letters, as given or, in a value from BioLang, upper case.
  final String seq;
  String get _tag;

  @override
  String toString() => seq;

  @override
  bool operator ==(Object other) =>
      other.runtimeType == runtimeType && (other as _Sequence).seq == seq;

  @override
  int get hashCode => Object.hash(runtimeType, seq);

  /// The number of bases or residues.
  int get length => seq.length;
}

/// A DNA sequence. BioLang checks the letters when it receives it.
class Dna extends _Sequence {
  /// A DNA sequence of [seq]'s bases: `const Dna('ATGC')`.
  const Dna(super.seq);
  @override
  String get _tag => r'$dna';
}

/// An RNA sequence.
class Rna extends _Sequence {
  /// An RNA sequence of [seq]'s bases: `const Rna('AUGC')`.
  const Rna(super.seq);
  @override
  String get _tag => r'$rna';
}

/// A protein sequence.
class Protein extends _Sequence {
  /// A protein sequence of [seq]'s residues, one letter each:
  /// `const Protein('MKV')`.
  const Protein(super.seq);
  @override
  String get _tag => r'$protein';
}

/// A BioLang tuple: a fixed list of values.
class BlTuple {
  /// A tuple of [items], in order; the list is copied.
  BlTuple(List<Object?> items) : items = List.unmodifiable(items);

  /// The values, in order; the list cannot be changed.
  final List<Object?> items;

  @override
  bool operator ==(Object other) =>
      other is BlTuple && _sameList(other.items, items);

  @override
  int get hashCode => Object.hashAll(items);

  @override
  String toString() => 'BlTuple($items)';
}

/// A BioLang table: column names and rows of values.
class BlTable {
  /// A table with [columns], and [rows] each holding one value per column
  /// (the rows are copied):
  ///
  /// ```dart
  /// BlTable(['gene', 'count'], [['TP53', 120], ['MYC', 45]]);
  /// ```
  ///
  /// Throws an [ArgumentError] if a row has more or fewer values than there
  /// are columns.
  BlTable(List<String> columns, [List<List<Object?>> rows = const []])
      : columns = List.unmodifiable(columns),
        rows = [for (final row in rows) List<Object?>.of(row)] {
    for (var i = 0; i < this.rows.length; i++) {
      if (this.rows[i].length != this.columns.length) {
        throw ArgumentError(
            'row $i has ${this.rows[i].length} values for ${this.columns.length} columns');
      }
    }
  }

  /// The table's variable dictionary, or null: variable and value labels,
  /// user-missing codes and measurement levels, as `set_missing`,
  /// `set_var_label` and the like set them or SPSS, Stata and SAS files give
  /// them. It goes back to BioLang with the table, so a later `col_mean`
  /// still leaves out the missing codes. Its form, as decoded JSON:
  /// `{"dataset_label": ..., "columns": {"name": {"label": ...,
  /// "value_labels": {...}, "missing": [...], "measure": ...}}}`. Entries for
  /// columns the table no longer has are ignored.
  Map<String, Object?>? meta;

  /// From `[{"gene": ..., "count": ...}, ...]`; the first record names the columns.
  factory BlTable.fromRecords(List<Map<String, Object?>> records) {
    final columns = records.isEmpty ? <String>[] : records.first.keys.toList();
    return BlTable(columns, [
      for (final r in records) [for (final c in columns) r[c]]
    ]);
  }

  /// The column names, in order; the list cannot be changed.
  final List<String> columns;

  /// The rows, each one value per column, in column order.
  final List<List<Object?>> rows;

  /// The values of one column.
  ///
  /// Throws an [ArgumentError] if the table has no column [name].
  List<Object?> column(String name) {
    final index = columns.indexOf(name);
    if (index < 0) throw ArgumentError('no column $name');
    return [for (final row in rows) row[index]];
  }

  /// The rows as records.
  List<Map<String, Object?>> toRecords() => [
        for (final row in rows)
          {for (var j = 0; j < columns.length; j++) columns[j]: row[j]}
      ];

  /// The number of rows.
  int get length => rows.length;

  @override
  bool operator ==(Object other) =>
      other is BlTable &&
      _sameList(other.columns, columns) &&
      other.rows.length == rows.length &&
      Iterable<int>.generate(rows.length)
          .every((i) => _sameList(other.rows[i], rows[i]));

  @override
  int get hashCode => Object.hash(Object.hashAll(columns), rows.length);

  @override
  String toString() => 'BlTable(${rows.length} x ${columns.length}: $columns)';
}

/// A BioLang matrix of doubles, stored row by row.
class Matrix {
  /// A matrix of [nrow] rows and [ncol] columns from [data], row by row,
  /// with optional row and column names:
  ///
  /// ```dart
  /// Matrix(2, 2, [1, 2, 3, 4], colNames: ['a', 'b']);
  /// ```
  ///
  /// Throws an [ArgumentError] if [data] does not hold `nrow * ncol`
  /// values.
  Matrix(this.nrow, this.ncol, List<double> data,
      {this.rowNames, this.colNames, this.levels})
      : data = List.unmodifiable(data) {
    if (data.length != nrow * ncol) {
      throw ArgumentError('${data.length} values do not fill $nrow x $ncol');
    }
  }

  /// The number of rows.
  final int nrow;

  /// The number of columns.
  final int ncol;

  /// The values, row by row: `nrow * ncol` of them. The list cannot be
  /// changed.
  final List<double> data;

  /// The row names, or null when the rows have none.
  final List<String>? rowNames;

  /// The column names, or null when the columns have none.
  final List<String>? colNames;

  /// Of a design from modelMatrix(), the categories of each factor, the
  /// reference first; null for any other matrix. A contrast with `versus`
  /// needs them. Two matrices that differ only here are equal.
  final Map<String, List<String>>? levels;

  /// The value at [row] and [column], both counted from 0.
  double at(int row, int column) => data[row * ncol + column];

  @override
  bool operator ==(Object other) =>
      other is Matrix &&
      other.nrow == nrow &&
      other.ncol == ncol &&
      _sameList(other.data, data) &&
      _sameList(other.rowNames, rowNames) &&
      _sameList(other.colNames, colNames);

  @override
  int get hashCode => Object.hash(nrow, ncol, Object.hashAll(data));

  @override
  String toString() => 'Matrix($nrow x $ncol)';
}

/// A BioLang value with no Dart form (a variant, an interval, a stream, a
/// function...): its type, how BioLang displays it, and its fields when it
/// has them. The session keeps the value under [handle], so passing an
/// Opaque back to the same session (in a call or a set) gives BioLang the
/// value itself. Handles last until [Session.release] or the session closes.
class Opaque {
  /// A value of BioLang [type] that BioLang displays as [text]. The package
  /// makes these from results, with the session's [handle] for the value and
  /// its [fields] when it has them.
  const Opaque(this.type, this.text, {this.handle, this.fields});

  /// The value's BioLang type: `Range`, `Stream`, `Function`...
  final String type;

  /// How BioLang displays the value: `1..4`.
  final String text;

  /// The session's number for the value; null for one that cannot go back.
  final int? handle;

  /// The value's fields, for reading, when it has them.
  final Map<String, Object?>? fields;

  @override
  String toString() => '<BioLang $type> $text';
}

bool _sameList(List<Object?>? a, List<Object?>? b) {
  if (a == null || b == null) return a == b;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// The wire format: Dart values to and from the JSON the C interface speaks.
abstract final class Wire {
  static const _maxDepth = 200;

  /// A Dart value as wire JSON text.
  static String encode(Object? value) => jsonEncode(_toWire(value, 0));

  /// [text], or an [ArgumentError] if it holds a lone surrogate (half of a
  /// UTF-16 pair). That has no UTF-8 form, and BioLang strings are UTF-8.
  static String checkText(String text, String what) {
    for (var i = 0; i < text.length; i++) {
      final unit = text.codeUnitAt(i);
      if (unit < 0xD800 || unit > 0xDFFF) continue;
      if (unit <= 0xDBFF &&
          i + 1 < text.length &&
          (text.codeUnitAt(i + 1) & 0xFC00) == 0xDC00) {
        i++;
        continue;
      }
      throw ArgumentError('$what holds a lone UTF-16 surrogate '
          '(0x${unit.toRadixString(16).toUpperCase()} at index $i), '
          'which has no UTF-8 form');
    }
    return text;
  }

  static List<String> _checkTexts(List<String> texts, String what) {
    for (final text in texts) {
      checkText(text, what);
    }
    return texts;
  }

  /// A Dart value from wire JSON (already parsed with `jsonDecode`).
  static Object? decode(Object? json) {
    if (json is List) return [for (final item in json) decode(item)];
    if (json is! Map) return json;
    final map = json.cast<String, Object?>();
    if (map.containsKey(r'$handle')) {
      final shown = map['fields'] as Map?;
      return Opaque(
        map['type'] as String? ?? '',
        map['text'] as String? ?? '',
        handle: map[r'$handle'] as int,
        fields: shown == null
            ? null
            : {
                for (final e in shown.cast<String, Object?>().entries)
                  e.key: decode(e.value)
              },
      );
    }
    if (!map.keys.any((k) => k.startsWith(r'$'))) {
      return {for (final e in map.entries) e.key: decode(e.value)};
    }
    if (map.length != 1) {
      throw FormatException('a wire tag object has one key, not ${map.keys}');
    }
    final MapEntry(key: tag, value: body) = map.entries.single;
    switch (tag) {
      case r'$float':
        return switch (body) {
          'NaN' => double.nan,
          'Infinity' => double.infinity,
          '-Infinity' => double.negativeInfinity,
          _ => throw FormatException('unknown \$float $body'),
        };
      case r'$dna':
        return Dna(body as String);
      case r'$rna':
        return Rna(body as String);
      case r'$protein':
        return Protein(body as String);
      case r'$set':
        return <Object?>{for (final item in body as List) decode(item)};
      case r'$tuple':
        return BlTuple([for (final item in body as List) decode(item)]);
      case r'$map':
      case r'$record':
        return {
          for (final e in (body as Map).cast<String, Object?>().entries)
            e.key: decode(e.value)
        };
      case r'$table':
        final table = (body as Map).cast<String, Object?>();
        return BlTable(
          (table['columns'] as List).cast<String>(),
          [
            for (final row in table['rows'] as List)
              [for (final cell in row as List) decode(cell)]
          ],
        )..meta = (table['meta'] as Map?)?.cast<String, Object?>();
      case r'$matrix':
        final m = (body as Map).cast<String, Object?>();
        return Matrix(
          m['nrow'] as int,
          m['ncol'] as int,
          [for (final x in m['data'] as List) (decode(x) as num).toDouble()],
          rowNames: (m['row_names'] as List?)?.cast<String>(),
          colNames: (m['col_names'] as List?)?.cast<String>(),
          levels: (m['levels'] as Map?)?.map((factor, categories) => MapEntry(
              factor as String, (categories as List).cast<String>())),
        );
      case r'$opaque':
        final o = (body as Map).cast<String, Object?>();
        return Opaque(o['type'] as String, o['text'] as String);
      default:
        throw FormatException('unknown wire tag $tag');
    }
  }

  static Object? _toWire(Object? value, int depth) {
    if (depth > _maxDepth) {
      throw ArgumentError(
          'the value nests more than $_maxDepth deep; does a list or map contain itself?');
    }
    final next = depth + 1;
    return switch (value) {
      null || bool() || int() => value,
      String() => checkText(value, 'a string'),
      // jsonEncode writes a whole double as 6.0, so it stays a Float.
      double() when value.isFinite => value,
      double() => {
          r'$float':
              value.isNaN ? 'NaN' : (value > 0 ? 'Infinity' : '-Infinity')
        },
      _Sequence() => {value._tag: checkText(value.seq, 'a sequence')},
      BlTuple() => {
          r'$tuple': [for (final item in value.items) _toWire(item, next)]
        },
      BlTable() => {
          r'$table': {
            'columns': _checkTexts(value.columns, 'a column name'),
            'rows': [
              for (final row in value.rows)
                [for (final cell in row) _toWire(cell, next)]
            ],
            if (value.meta != null) 'meta': value.meta,
          }
        },
      Matrix() => {
          r'$matrix': {
            'nrow': value.nrow,
            'ncol': value.ncol,
            'data': [for (final x in value.data) _toWire(x, next)],
            if (value.rowNames != null)
              'row_names': _checkTexts(value.rowNames!, 'a row name'),
            if (value.colNames != null)
              'col_names': _checkTexts(value.colNames!, 'a column name'),
            if (value.levels != null)
              'levels': {
                for (final MapEntry(:key, :value) in value.levels!.entries)
                  key: _checkTexts(value, 'a category')
              },
          }
        },
      Opaque(handle: final int handle) => {r'$handle': handle},
      Opaque() => throw ArgumentError(
          'a ${value.type} came out of BioLang without a Dart form and cannot be sent back'),
      Set() => {
          r'$set': [for (final item in value) _toWire(item, next)]
        },
      Iterable() => [for (final item in value) _toWire(item, next)],
      Map() => _record(value, next),
      _ => throw ArgumentError(
          'BioLang has no value for a Dart ${value.runtimeType}'),
    };
  }

  static Object _record(Map<Object?, Object?> map, int depth) {
    final fields = <String, Object?>{};
    for (final entry in map.entries) {
      final key = entry.key;
      if (key is! String) {
        throw ArgumentError(
            "a record's keys are strings; this map has the key $key");
      }
      fields[checkText(key, 'a record key')] = _toWire(entry.value, depth);
    }
    return fields.keys.any((k) => k.startsWith(r'$'))
        ? {r'$record': fields}
        : fields;
  }
}
