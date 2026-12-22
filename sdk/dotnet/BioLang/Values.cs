using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace BioLang;

/// <summary>
/// A DNA sequence, as a builtin method typed to return DNA gives it. It
/// converts to its wire value on its own, so it can be passed straight back
/// to another method or to <see cref="Session.Call"/>.
/// </summary>
/// <param name="Seq">The bases, as BioLang holds them (upper case).</param>
public sealed record Dna(string Seq)
{
    /// <summary>The bases.</summary>
    public override string ToString() => Seq;

    /// <summary>The sequence as a wire value: <c>{"$dna": "ACGT"}</c>.</summary>
    public static implicit operator JsonNode(Dna value) => Wire.Dna(value.Seq);
}

/// <summary>
/// An RNA sequence, as a builtin method returns it (<c>session.Transcribe(...)</c>).
/// It converts to its wire value on its own.
/// </summary>
/// <param name="Seq">The bases, as BioLang holds them (upper case).</param>
public sealed record Rna(string Seq)
{
    /// <summary>The bases.</summary>
    public override string ToString() => Seq;

    /// <summary>The sequence as a wire value: <c>{"$rna": "ACGU"}</c>.</summary>
    public static implicit operator JsonNode(Rna value) => Wire.Rna(value.Seq);
}

/// <summary>
/// A protein sequence, as a builtin method returns it (<c>session.Translate(...)</c>).
/// It converts to its wire value on its own.
/// </summary>
/// <param name="Seq">The residues, one letter each.</param>
public sealed record Protein(string Seq)
{
    /// <summary>The residues.</summary>
    public override string ToString() => Seq;

    /// <summary>The sequence as a wire value: <c>{"$protein": "MKV"}</c>.</summary>
    public static implicit operator JsonNode(Protein value) => Wire.Protein(value.Seq);
}

/// <summary>
/// A BioLang table, as a builtin method returns it (<c>session.ToTable(...)</c>):
/// column names and rows of wire values. It converts to its wire value on
/// its own, so it can be passed straight back to another method.
/// </summary>
/// <example>
/// <code>
/// var table = session.ToTable(rows);
/// foreach (var gene in table.Column("gene")) Console.WriteLine(gene);
/// </code>
/// </example>
public sealed class Table
{
    private readonly JsonNode?[][] _rows;

    /// <summary>A table from column names and rows; each row has a value per column.</summary>
    /// <param name="columns">The column names, in order.</param>
    /// <param name="rows">The rows, each one value per column, as wire values.</param>
    /// <param name="meta">The variable dictionary, as <see cref="Meta"/> describes it; usually
    /// one BioLang gave, passed on.</param>
    /// <exception cref="ArgumentException">A row has more or fewer values than there are columns.</exception>
    public Table(IReadOnlyList<string> columns, IEnumerable<JsonNode?[]> rows, JsonObject? meta = null)
    {
        Columns = columns.ToArray();
        _rows = rows.ToArray();
        Meta = meta;
        for (var i = 0; i < _rows.Length; i++)
        {
            if (_rows[i].Length != Columns.Count)
            {
                throw new ArgumentException($"table row {i} has {_rows[i].Length} values for {Columns.Count} columns");
            }
        }
    }

    /// <summary>The column names, in order.</summary>
    public IReadOnlyList<string> Columns { get; }

    /// <summary>The rows, each one wire value per column.</summary>
    public IReadOnlyList<IReadOnlyList<JsonNode?>> Rows => _rows;

    /// <summary>The number of rows.</summary>
    public int RowCount => _rows.Length;

    /// <summary>
    /// The table's variable dictionary, or null: variable and value labels, user-missing
    /// codes and measurement levels, as <c>set_missing</c>, <c>set_var_label</c> and the
    /// like set them, or as SPSS, Stata and SAS files give them. It goes back to BioLang
    /// with the table, so a later <c>col_mean</c> still leaves out the missing codes. Its
    /// form: <c>{"dataset_label": ..., "columns": {"name": {"label": ..., "value_labels":
    /// {...}, "missing": [...], "measure": ...}}}</c>. Entries for columns the table no
    /// longer has are ignored.
    /// </summary>
    public JsonObject? Meta { get; }

    /// <summary>One column's values, top to bottom.</summary>
    /// <param name="name">The column's name.</param>
    /// <exception cref="KeyNotFoundException">The table has no column of that name.</exception>
    public IReadOnlyList<JsonNode?> Column(string name)
    {
        var index = Columns.ToList().IndexOf(name);
        if (index < 0) throw new KeyNotFoundException($"the table has no column {name}");
        return _rows.Select(row => row[index]).ToArray();
    }

    /// <summary>
    /// One column's values as <typeparamref name="T"/>: <c>double</c>, <c>long</c>,
    /// <c>int</c>, <c>bool</c>, <c>string</c>, <see cref="Dna"/>, <see cref="Rna"/>
    /// or <see cref="Protein"/>. As <c>string</c>, a sequence gives its letters.
    /// Where values may be missing, take <c>double?</c>, <c>string?</c>
    /// and the like; a missing string or sequence is null.
    /// </summary>
    /// <param name="name">The column's name.</param>
    /// <exception cref="KeyNotFoundException">The table has no column of that name.</exception>
    /// <exception cref="BioLangException">A value is of another type, or missing where
    /// <typeparamref name="T"/> has no null; the message names the row.</exception>
    /// <example>
    /// <code>
    /// foreach (var read in table.Column&lt;Dna&gt;("seq")) Console.WriteLine(read.Seq.Length);
    /// </code>
    /// </example>
    public IReadOnlyList<T> Column<T>(string name) =>
        Column(name).Select((cell, row) => ReturnType.Cell<T>(name, row, cell)!).ToArray();

    /// <summary>The table as a wire value, <c>{"$table": {"columns": [...], "rows": [...], "meta": {...}}}</c>;
    /// <c>meta</c> only when it has a dictionary.</summary>
    public static implicit operator JsonNode(Table value)
    {
        var node = Wire.Table([.. value.Columns], value._rows.Select(row => row.Select(cell => cell?.DeepClone()).ToArray()).ToArray());
        if (value.Meta is not null) node["$table"]!["meta"] = value.Meta.DeepClone();
        return node;
    }

    /// <summary>Its size and columns, as <c>Table(2 x 3: gene, count, score)</c>.</summary>
    public override string ToString() => $"Table({RowCount} x {Columns.Count}: {string.Join(", ", Columns)})";

    // The wire value's columns and rows, each cell its own node.
    internal static Table FromWire(JsonObject body)
    {
        var columns = body["columns"]?.AsArray().Select(c => c!.GetValue<string>()).ToArray() ?? [];
        var rows = body["rows"]?.AsArray().Select(r => r!.AsArray().Select(cell => cell?.DeepClone()).ToArray()) ?? [];
        return new Table(columns, rows, body["meta"]?.DeepClone() as JsonObject);
    }
}

// Wire.From writes the SDK's own values as their wire values.
internal sealed class WireValueConverter : JsonConverterFactory
{
    public override bool CanConvert(Type type) =>
        type == typeof(Dna) || type == typeof(Rna) || type == typeof(Protein) || type == typeof(Table);

    public override JsonConverter CreateConverter(Type type, JsonSerializerOptions options) =>
        (JsonConverter)Activator.CreateInstance(typeof(Converter<>).MakeGenericType(type))!;

    private sealed class Converter<T> : JsonConverter<T>
    {
        public override T Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
            throw new NotSupportedException("wire values are read with Session's methods, not deserialized");

        public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options)
        {
            JsonNode node = value switch
            {
                Dna dna => dna,
                Rna rna => rna,
                Protein protein => protein,
                Table table => table,
                _ => throw new NotSupportedException(typeof(T).Name),
            };
            Wire.WriteTo(writer, node);
        }
    }
}
