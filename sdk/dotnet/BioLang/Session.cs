using System.Buffers;
using System.Collections;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

namespace BioLang;

/// <summary>What a call gave back: whether it worked, its value in the wire
/// format, what it printed, and the error if it failed.</summary>
public sealed record Result(bool Ok, JsonNode? Value, string Output, string? ErrorKind, string? ErrorMessage)
{
    internal static Result Parse(string json)
    {
        var node = JsonNode.Parse(json)!.AsObject();
        var error = node["error"] as JsonObject;
        // Taken out of the reply rather than copied: a parsed list is read
        // into nodes only when something looks inside it.
        var value = node["value"];
        node.Remove("value");
        return new Result(
            node["ok"]!.GetValue<bool>(),
            value,
            node["output"]?.GetValue<string>() ?? "",
            error?["kind"]?.GetValue<string>(),
            error?["message"]?.GetValue<string>());
    }

    /// <summary>The value, or a <see cref="BioLangException"/> if the call failed.</summary>
    public JsonNode? ValueOrThrow() =>
        Ok ? Value : throw new BioLangException(ErrorKind ?? "Error", ErrorMessage ?? "", Output);
}

/// <summary>A BioLang error, with what was printed before it.</summary>
public sealed class BioLangException(string kind, string message, string output)
    : Exception(message.StartsWith(kind + ":", StringComparison.Ordinal) ? message : $"{kind}: {message}")
{
    // A message from Eval already starts with its kind and points into the
    // source, so the kind is not added twice.
    public string Kind { get; } = kind;
    public string Output { get; } = output;
}

/// <summary>
/// A BioLang session: variables and functions persist across calls. Calls to
/// one session from several threads take turns. Dispose it to free the engine
/// state it holds.
/// </summary>
public sealed class Session : IDisposable
{
    private ulong _id;
    // Kept here so the garbage collector cannot free the delegate while the
    // library still holds a pointer to it.
    private Native.OutputCallback? _callback;
    // Held for each call, so calls take turns here rather than in the
    // engine's queue, and EvalAsync knows which call its interrupts reach.
    private readonly object _calls = new();

    private Result Run(Func<ulong, IntPtr> call)
    {
        lock (_calls)
        {
            return Result.Parse(Native.Take(call(Id)));
        }
    }

    public Session()
    {
        // A library built for another interface would misread every call, so
        // refuse it here, as the Go and Dart packages do when they open it.
        var spoken = Native.InterfaceVersion();
        if (spoken != InterfaceVersion)
        {
            throw new InvalidOperationException(
                $"the BioLang library speaks interface {spoken}; this package speaks {InterfaceVersion}");
        }
        _id = Native.SessionOpen();
        if (_id == 0)
        {
            throw new InvalidOperationException("the BioLang engine could not open a session");
        }
    }

    /// <summary>The engine's version.</summary>
    public static string EngineVersion => Marshal.PtrToStringUTF8(Native.Version()) ?? "";

    /// <summary>The C interface version this SDK speaks.</summary>
    public const uint InterfaceVersion = 1;

    /// <summary>True when the loaded library speaks this SDK's interface version.</summary>
    public static bool LibraryMatches => Native.InterfaceVersion() == InterfaceVersion;

    /// <summary>Runs BioLang source; the value is the last expression's.</summary>
    public Result Eval(string source) => Run(id => Native.Eval(id, source));

    /// <summary>Calls a builtin, or a function the session defined, with wire values.</summary>
    public Result Call(string function, params JsonNode?[] arguments)
    {
        var json = new JsonArray(arguments).ToJsonString();
        return Run(id => Native.Call(id, function, json));
    }

    /// <summary>A session variable.</summary>
    public Result Get(string name) => Run(id => Native.Get(id, name));

    /// <summary>Defines a session variable from a wire value.</summary>
    public Result Set(string name, JsonNode? value) =>
        Run(id => Native.Set(id, name, value?.ToJsonString() ?? "null"));

    /// <summary>
    /// Lets the session forget a value it sent out as
    /// <c>{"$handle": n, ...}</c>, so its memory can go before the session
    /// closes. Sending <c>{"$handle": n}</c> afterwards fails, and so does
    /// releasing it again: the result is a failure of kind "ArgumentError".
    /// </summary>
    public Result Release(ulong handle) =>
        Native.HandleRelease(Id, handle) == 0
            ? new Result(true, null, "", null, null)
            : new Result(false, null, "", "ArgumentError", $"no value with handle {handle} in this session");

    /// <summary>
    /// <see cref="Release(ulong)"/> for the value a call gave back: an object
    /// with a <c>$handle</c>.
    /// </summary>
    public Result Release(JsonNode? value) =>
        value is JsonObject held && held["$handle"] is JsonValue handle && handle.TryGetValue(out ulong n)
            ? Release(n)
            : new Result(false, null, "", "ArgumentError", "only a value sent out by handle can be released");

    /// <summary>
    /// Sends what the session prints to <paramref name="onOutput"/> as it is
    /// printed. It runs on the session's engine thread while a call waits;
    /// null puts printing back in each result's Output. The handler must not
    /// call back into this session.
    /// </summary>
    public void OnOutput(Action<string>? onOutput)
    {
        if (onOutput is null)
        {
            Native.SessionSetOutput(Id, IntPtr.Zero, IntPtr.Zero);
            _callback = null;
            return;
        }
        var callback = new Native.OutputCallback((_, text) => onOutput(Marshal.PtrToStringUTF8(text) ?? ""));
        Native.SessionSetOutput(Id, Marshal.GetFunctionPointerForDelegate(callback), IntPtr.Zero);
        _callback = callback;
    }

    /// <summary>
    /// Asks the running call to stop, from any thread: it returns a failed
    /// result of kind "Interrupted", and the session stays usable. Does
    /// nothing when no call is running.
    /// </summary>
    public void Interrupt() => Native.SessionInterrupt(Id);

    /// <summary>
    /// Runs <see cref="Eval"/> on a worker thread; cancelling the token
    /// interrupts it, and the result is a failure of kind "Interrupted". A
    /// token cancelled before the call starts stops it from starting.
    /// </summary>
    public async Task<Result> EvalAsync(string source, CancellationToken cancellation = default)
    {
        var id = Id;
        var state = new CallState();
        var call = Task.Run(() =>
        {
            lock (_calls)
            {
                lock (state) state.Started = true;
                try
                {
                    return cancellation.IsCancellationRequested
                        ? new Result(false, null, "", "Interrupted", "the call was cancelled before it started")
                        : Eval(source);
                }
                finally
                {
                    lock (state) state.Finished = true;
                }
            }
        });
        using var registration = cancellation.Register(() => _ = InterruptUntilFinished(id, state));
        return await call.ConfigureAwait(false);
    }

    private sealed class CallState
    {
        public bool Started;
        public bool Finished;
    }

    // An interrupt stops only a call that is running, and the token can be
    // cancelled before this call reaches the engine, so it is sent until the
    // call returns. It is sent only between Started and Finished, with the
    // state locked: then this call holds _calls, so the engine is running it
    // or no call at all. Before it starts (waiting behind another call),
    // nothing is sent; on its turn it sees the token and does not run.
    private static async Task InterruptUntilFinished(ulong id, CallState state)
    {
        while (true)
        {
            lock (state)
            {
                if (state.Finished) return;
                if (state.Started) Native.SessionInterrupt(id);
            }
            await Task.Delay(10).ConfigureAwait(false);
        }
    }

    private ulong Id => _id != 0 ? _id : throw new ObjectDisposedException(nameof(Session));

    public void Dispose()
    {
        // Once closing returns, the library no longer calls the callback, even
        // from a call still running, so the delegate may go.
        var id = Interlocked.Exchange(ref _id, 0);
        if (id != 0)
        {
            Native.SessionClose(id);
            _callback = null;
        }
        GC.SuppressFinalize(this);
    }

    ~Session()
    {
        if (_id != 0)
        {
            Native.SessionClose(_id);
        }
    }
}

/// <summary>Wire values for the BioLang types JSON has no word for.</summary>
/// <remarks>
/// A .NET double or float is a BioLang Float even when it is whole: 1.0 goes
/// as <c>1.0</c>, not <c>1</c>, and NaN and the infinities as
/// <c>{"$float": "NaN"}</c> and so on.
/// </remarks>
public static class Wire
{
    public static JsonNode Dna(string bases) => new JsonObject { ["$dna"] = bases };
    public static JsonNode Rna(string bases) => new JsonObject { ["$rna"] = bases };
    public static JsonNode Protein(string residues) => new JsonObject { ["$protein"] = residues };
    public static JsonNode Set(params JsonNode?[] items) => new JsonObject { ["$set"] = new JsonArray(items) };

    /// <summary>A table from column names and rows of values.</summary>
    public static JsonNode Table(string[] columns, params JsonNode?[][] rows) => new JsonObject
    {
        ["$table"] = new JsonObject
        {
            ["columns"] = new JsonArray(columns.Select(c => (JsonNode?)c).ToArray()),
            ["rows"] = new JsonArray(rows.Select(r => (JsonNode?)new JsonArray(r)).ToArray()),
        },
    };

    /// <summary>
    /// A table from named columns of plain .NET values (a <c>double[]</c>, a
    /// <c>List&lt;string&gt;</c>...), all the same length. Like a list from
    /// <see cref="From{T}"/>, it is copied now and written to JSON in one pass
    /// when it is sent, with no node for each cell; it is a value to send, and
    /// reads as an array or object only through its JSON text.
    /// </summary>
    public static JsonNode Columns(params (string Name, IEnumerable Values)[] columns)
    {
        var copies = columns.Select(c => Column.Of(c.Values)).ToArray();
        for (var i = 1; i < copies.Length; i++)
        {
            if (copies[i].Count != copies[0].Count)
            {
                throw new ArgumentException(
                    $"column {columns[i].Name} has {copies[i].Count} values; {columns[0].Name} has {copies[0].Count}");
            }
        }
        return Deferred(new ColumnTable(columns.Select(c => c.Name).ToArray(), copies));
    }

    /// <summary>
    /// Plain .NET data (numbers, strings, lists, dictionaries) as a wire value.
    /// An array or list of numbers, strings or booleans is copied and written to
    /// JSON in one pass when it is sent, with no node for each element.
    /// </summary>
    public static JsonNode? From<T>(T value)
    {
        if (value is null) return null;
        if (value is JsonNode node) return node;
        if (value is IEnumerable sequence and not string and not IDictionary && Column.TryOf(sequence) is { } column)
        {
            return Deferred(new ColumnList(column));
        }
        var buffer = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            JsonSerializer.Serialize(writer, value, Options);
        }
        return JsonNode.Parse(buffer.WrittenSpan);
    }

    private static JsonNode Deferred<TValue>(TValue value) =>
        JsonValue.Create(value, (JsonTypeInfo<TValue>)Options.GetTypeInfo(typeof(TValue)))!;

    private static readonly JsonSerializerOptions Options = new()
    {
        TypeInfoResolver = new DefaultJsonTypeInfoResolver(),
        Converters = { new FloatConverter(), new SingleConverter(), new ColumnListConverter(), new ColumnTableConverter() },
    };

    // A column copied into a typed array, so writing it boxes nothing.
    private abstract class Column
    {
        public abstract int Count { get; }
        public abstract void Write(Utf8JsonWriter writer, int index);

        public static Column Of(IEnumerable values) => TryOf(values) ?? new Objects(values.Cast<object?>().ToArray());

        public static Column? TryOf(IEnumerable values) => values switch
        {
            IEnumerable<double> doubles => new Doubles(doubles.ToArray()),
            IEnumerable<float> floats => new Doubles(floats.Select(f => (double)f).ToArray()),
            IEnumerable<long> longs => new Longs(longs.ToArray()),
            IEnumerable<int> ints => new Longs(ints.Select(i => (long)i).ToArray()),
            IEnumerable<string?> strings => new Strings(strings.ToArray()),
            IEnumerable<bool> bools => new Bools(bools.ToArray()),
            _ => null,
        };

        private sealed class Doubles(double[] values) : Column
        {
            public override int Count => values.Length;
            public override void Write(Utf8JsonWriter writer, int index) => FloatConverter.WriteFloat(writer, values[index]);
        }

        private sealed class Longs(long[] values) : Column
        {
            public override int Count => values.Length;
            public override void Write(Utf8JsonWriter writer, int index) => writer.WriteNumberValue(values[index]);
        }

        private sealed class Strings(string?[] values) : Column
        {
            public override int Count => values.Length;
            public override void Write(Utf8JsonWriter writer, int index)
            {
                if (values[index] is { } text) writer.WriteStringValue(text);
                else writer.WriteNullValue();
            }
        }

        private sealed class Bools(bool[] values) : Column
        {
            public override int Count => values.Length;
            public override void Write(Utf8JsonWriter writer, int index) => writer.WriteBooleanValue(values[index]);
        }

        private sealed class Objects(object?[] values) : Column
        {
            public override int Count => values.Length;
            public override void Write(Utf8JsonWriter writer, int index)
            {
                switch (values[index])
                {
                    case null: writer.WriteNullValue(); break;
                    case JsonNode node: node.WriteTo(writer); break;
                    case var value: JsonSerializer.Serialize(writer, value, value.GetType(), Options); break;
                }
            }
        }
    }

    private sealed record ColumnList(Column Values);

    private sealed record ColumnTable(string[] Names, Column[] Columns);

    private sealed class ColumnListConverter : JsonConverter<ColumnList>
    {
        public override ColumnList Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>
            throw new NotSupportedException("a wire list is written, not read");

        public override void Write(Utf8JsonWriter writer, ColumnList list, JsonSerializerOptions options)
        {
            writer.WriteStartArray();
            for (var i = 0; i < list.Values.Count; i++) list.Values.Write(writer, i);
            writer.WriteEndArray();
        }
    }

    private sealed class ColumnTableConverter : JsonConverter<ColumnTable>
    {
        public override ColumnTable Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>
            throw new NotSupportedException("a wire table is written, not read");

        public override void Write(Utf8JsonWriter writer, ColumnTable table, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            writer.WritePropertyName("$table");
            writer.WriteStartObject();
            writer.WriteStartArray("columns");
            foreach (var name in table.Names) writer.WriteStringValue(name);
            writer.WriteEndArray();
            writer.WriteStartArray("rows");
            var rows = table.Columns.Length == 0 ? 0 : table.Columns[0].Count;
            for (var row = 0; row < rows; row++)
            {
                writer.WriteStartArray();
                foreach (var column in table.Columns) column.Write(writer, row);
                writer.WriteEndArray();
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
            writer.WriteEndObject();
        }
    }

    private sealed class FloatConverter : JsonConverter<double>
    {
        public override double Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>
            reader.GetDouble();

        public override void Write(Utf8JsonWriter writer, double value, JsonSerializerOptions options) =>
            WriteFloat(writer, value);

        // Shortest round-trip text, with ".0" added when that has neither a
        // fraction nor an exponent, so the engine reads a Float.
        internal static void WriteFloat(Utf8JsonWriter writer, double value)
        {
            if (!double.IsFinite(value))
            {
                writer.WriteStartObject();
                writer.WriteString("$float", double.IsNaN(value) ? "NaN" : value > 0 ? "Infinity" : "-Infinity");
                writer.WriteEndObject();
                return;
            }
            Span<byte> text = stackalloc byte[40];
            value.TryFormat(text, out var length, "R", CultureInfo.InvariantCulture);
            WriteNumber(writer, text, length);
        }

        internal static void WriteFloat(Utf8JsonWriter writer, float value)
        {
            if (!float.IsFinite(value))
            {
                WriteFloat(writer, (double)value);
                return;
            }
            Span<byte> text = stackalloc byte[40];
            value.TryFormat(text, out var length, "R", CultureInfo.InvariantCulture);
            WriteNumber(writer, text, length);
        }

        private static void WriteNumber(Utf8JsonWriter writer, Span<byte> text, int length)
        {
            if (text[..length].IndexOfAny((byte)'.', (byte)'E') < 0)
            {
                text[length++] = (byte)'.';
                text[length++] = (byte)'0';
            }
            writer.WriteRawValue(text[..length], skipInputValidation: true);
        }
    }

    private sealed class SingleConverter : JsonConverter<float>
    {
        public override float Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>
            reader.GetSingle();

        public override void Write(Utf8JsonWriter writer, float value, JsonSerializerOptions options) =>
            FloatConverter.WriteFloat(writer, value);
    }
}

// bl_handle_release is declared here rather than with the rest of the C
// interface in Native.cs; the class is partial, so it is the same Native.
internal static partial class Native
{
    [LibraryImport(Library, EntryPoint = "bl_handle_release")]
    internal static partial int HandleRelease(ulong session, ulong handle);
}
