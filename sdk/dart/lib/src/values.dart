// BioLang values in Dart, and the wire format they cross the C interface in
// (crates/bl-ffi/src/wire.rs describes it).

import 'dart:convert';

/// An error from BioLang. [kind] names it: `NameError`, `TypeError`,
/// `Interrupted`, or `ArgumentError` for a value BioLang cannot take.
class BioLangException implements Exception {
  BioLangException(this.kind, this.message, [this.output = '']);

  final String kind;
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

  final String seq;
  String get _tag;

  @override
  String toString() => seq;

  @override
  bool operator ==(Object other) =>
      other.runtimeType == runtimeType && (other as _Sequence).seq == seq;

  @override
  int get hashCode => Object.hash(runtimeType, seq);

  int get length => seq.length;
}

/// A DNA sequence. BioLang checks the letters when it receives it.
class Dna extends _Sequence {
  const Dna(super.seq);
  @override
  String get _tag => r'$dna';
}

/// An RNA sequence.
class Rna extends _Sequence {
  const Rna(super.seq);
  @override
  String get _tag => r'$rna';
}

/// A protein sequence.
class Protein extends _Sequence {
  const Protein(super.seq);
  @override
  String get _tag => r'$protein';
}

/// A BioLang tuple: a fixed list of values.
class BlTuple {
  BlTuple(List<Object?> items) : items = List.unmodifiable(items);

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

  /// From `[{"gene": ..., "count": ...}, ...]`; the first record names the columns.
  factory BlTable.fromRecords(List<Map<String, Object?>> records) {
    final columns = records.isEmpty ? <String>[] : records.first.keys.toList();
    return BlTable(columns, [
      for (final r in records) [for (final c in columns) r[c]]
    ]);
  }

  final List<String> columns;
  final List<List<Object?>> rows;

  /// The values of one column.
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
  Matrix(this.nrow, this.ncol, List<double> data,
      {this.rowNames, this.colNames})
      : data = List.unmodifiable(data) {
    if (data.length != nrow * ncol) {
      throw ArgumentError('${data.length} values do not fill $nrow x $ncol');
    }
  }

  final int nrow;
  final int ncol;
  final List<double> data;
  final List<String>? rowNames;
  final List<String>? colNames;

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

/// A BioLang value with no Dart form (a stream, an interval, a function...):
/// its type and how BioLang displays it. It cannot be sent back.
class Opaque {
  const Opaque(this.type, this.text);

  final String type;
  final String text;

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
        );
      case r'$matrix':
        final m = (body as Map).cast<String, Object?>();
        return Matrix(
          m['nrow'] as int,
          m['ncol'] as int,
          [for (final x in m['data'] as List) (decode(x) as num).toDouble()],
          rowNames: (m['row_names'] as List?)?.cast<String>(),
          colNames: (m['col_names'] as List?)?.cast<String>(),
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
          }
        },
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
