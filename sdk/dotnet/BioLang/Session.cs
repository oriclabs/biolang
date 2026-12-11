using System.Buffers;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace BioLang;

/// <summary>What a call gave back: whether it worked, its value in the wire
/// format, what it printed, and the error if it failed.</summary>
/// <param name="Ok">True when the call worked; false when it raised an error.</param>
/// <param name="Value">The value in BioLang's JSON wire format: the last
/// expression's for <see cref="Session.Eval"/>, the function's for
/// <see cref="Session.Call"/>. Null for nil, and when the call failed.</param>
/// <param name="Output">What the call printed, or "" when an
/// <see cref="Session.OnOutput"/> handler took it.</param>
/// <param name="ErrorKind">The error's kind (NameError, TypeError, Interrupted,
/// ArgumentError...), or null when the call worked.</param>
/// <param name="ErrorMessage">The error's message, or null when the call worked.</param>
public sealed record Result(bool Ok, JsonNode? Value, string Output, string? ErrorKind, string? ErrorMessage)
{
    internal static Result Parse(string json)
    {
        var node = JsonNode.Parse(json)!.AsObject();
        var error = node["error"] as JsonObject;
        return new Result(
            node["ok"]!.GetValue<bool>(),
            node["value"]?.DeepClone(),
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
    /// <summary>The error's kind: NameError, TypeError, Interrupted...</summary>
    public string Kind { get; } = kind;
    /// <summary>What the call printed before the error.</summary>
    public string Output { get; } = output;
}

/// <summary>
/// A BioLang session: variables and functions persist across calls. Calls to
/// one session from several threads take turns. Dispose it to free the engine
/// state it holds.
/// </summary>
/// <remarks>
/// Every builtin is also a method (Builtins.g.cs): <c>session.GcContent(Wire.Dna("ATGC"))</c>
/// is <c>session.Call("gc_content", Wire.Dna("ATGC")).ValueOrThrow()</c>.
/// </remarks>
public sealed partial class Session : IDisposable
{
    private ulong _id;
    // The OnOutput handler, and a weak handle to this session that the
    // library holds as the callback's context while a handler is set. The
    // callback is a static function (no delegate for the library to hold),
    // which is what iOS's ahead-of-time compiled .NET can call from native
    // code; the weak handle lets an undisposed session still be collected.
    private Action<string>? _onOutput;
    private GCHandle _self;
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

    /// <summary>Opens a session; throws if the library speaks another interface version.</summary>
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
        // Written out rather than put in a JsonArray, which would make each
        // node its child: a node passed to a second call would then throw
        // "the node already has a parent".
        string json;
        try
        {
            json = "[" + string.Join(",", arguments.Select(Wire.ToJson)) + "]";
        }
        catch (ArgumentException e)
        {
            return Refused(e);
        }
        return Run(id => Native.Call(id, function, json));
    }

    // A value with no wire form fails the call, as BioLang's own refusals do.
    private static Result Refused(ArgumentException e) => new(false, null, "", "ArgumentError", e.Message);

    // The generated methods (Builtins.g.cs) call through these two. Optional
    // arguments not given are trailing nulls, left off the call.
    private JsonNode? InvokeBuiltin(string function, int required, JsonNode?[] arguments)
    {
        var count = arguments.Length;
        while (count > required && arguments[count - 1] is null) count--;
        return Returned(Call(function, arguments[..count]));
    }

    // `params` gives null for a lone null argument; that is one nil.
    private JsonNode? InvokeVariadic(string function, JsonNode?[] fixedArguments, JsonNode?[]? rest) =>
        Returned(Call(function, [.. fixedArguments, .. rest ?? [null]]));

    // A method returns only the value, so what the call printed goes to the
    // console, as it does from the Go and Dart packages; with OnOutput set,
    // the handler has had it already and there is nothing here.
    private static JsonNode? Returned(Result result)
    {
        if (result.Output.Length > 0) Console.Out.Write(result.Output);
        return result.ValueOrThrow();
    }

    /// <summary>A session variable.</summary>
    public Result Get(string name) => Run(id => Native.Get(id, name));

    /// <summary>Defines a session variable from a wire value.</summary>
    public Result Set(string name, JsonNode? value)
    {
        string json;
        try
        {
            json = Wire.ToJson(value);
        }
        catch (ArgumentException e)
        {
            return Refused(e);
        }
        return Run(id => Native.Set(id, name, json));
    }

    /// <summary>
    /// Sends what the session prints to <paramref name="onOutput"/> as it is
    /// printed. It runs on the session's engine thread while a call waits;
    /// null puts printing back in each result's Output. The handler must not
    /// call back into this session. An exception it throws is dropped, as it
    /// cannot pass through the engine.
    /// </summary>
    public void OnOutput(Action<string>? onOutput)
    {
        var id = Id;
        if (onOutput is null)
        {
            // Once this returns the library no longer calls the callback.
            Native.SessionSetOutput(id, IntPtr.Zero, IntPtr.Zero);
            _onOutput = null;
            FreeSelf();
            return;
        }
        _onOutput = onOutput;
        if (!_self.IsAllocated)
        {
            _self = GCHandle.Alloc(this, GCHandleType.Weak);
        }
        unsafe
        {
            delegate* unmanaged[Cdecl]<IntPtr, IntPtr, void> printed = &Printed;
            Native.SessionSetOutput(id, (IntPtr)printed, GCHandle.ToIntPtr(_self));
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void Printed(IntPtr context, IntPtr text)
    {
        try
        {
            if (GCHandle.FromIntPtr(context).Target is Session { _onOutput: { } handler })
            {
                handler(Marshal.PtrToStringUTF8(text) ?? "");
            }
        }
        catch (Exception)
        {
            // An exception may not unwind into native code: it would end the process.
        }
    }

    private void FreeSelf()
    {
        if (_self.IsAllocated)
        {
            _self.Free();
        }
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

    /// <summary>Closes the session and frees its engine state. Disposing again does nothing.</summary>
    public void Dispose()
    {
        // Once closing returns, the library no longer calls the callback, even
        // from a call still running, so its context may go.
        var id = Interlocked.Exchange(ref _id, 0);
        if (id != 0)
        {
            Native.SessionClose(id);
            _onOutput = null;
            FreeSelf();
        }
        GC.SuppressFinalize(this);
    }

    /// <summary>Closes a session that was not disposed.</summary>
    ~Session()
    {
        if (_id != 0)
        {
            Native.SessionClose(_id);
            FreeSelf();
        }
    }
}

/// <summary>Wire values for the BioLang types JSON has no word for.</summary>
public static class Wire
{
    /// <summary>A DNA sequence; BioLang checks its letters.</summary>
    public static JsonNode Dna(string bases) => new JsonObject { ["$dna"] = bases };
    /// <summary>An RNA sequence; BioLang checks its letters.</summary>
    public static JsonNode Rna(string bases) => new JsonObject { ["$rna"] = bases };
    /// <summary>A protein sequence; BioLang checks its letters.</summary>
    public static JsonNode Protein(string residues) => new JsonObject { ["$protein"] = residues };
    /// <summary>A set: distinct values, in order.</summary>
    public static JsonNode Set(params JsonNode?[] items) => new JsonObject { ["$set"] = Children(items) };

    /// <summary>A table from column names and rows of values.</summary>
    public static JsonNode Table(string[] columns, params JsonNode?[][] rows) => new JsonObject
    {
        ["$table"] = new JsonObject
        {
            ["columns"] = new JsonArray(columns.Select(c => (JsonNode?)c).ToArray()),
            ["rows"] = new JsonArray(rows.Select(r => (JsonNode?)Children(r)).ToArray()),
        },
    };

    // A node belongs to one parent, so one already in a tree (taken from an
    // earlier result, say, or given twice) goes in as a copy.
    private static JsonArray Children(JsonNode?[] items)
    {
        var array = new JsonArray();
        foreach (var item in items) array.Add(item?.Parent is null ? item : item.DeepClone());
        return array;
    }

    /// <summary>
    /// Plain .NET data (numbers, strings, lists, dictionaries) as a wire value.
    /// A double, float or decimal stays a Float even when whole, and NaN and the
    /// infinities go tagged; a ulong above <see cref="long.MaxValue"/> throws
    /// <see cref="ArgumentException"/>, as a BioLang Int is 64-bit signed.
    /// A <see cref="BioLang.Dna"/>, <see cref="BioLang.Rna"/>,
    /// <see cref="BioLang.Protein"/> or <see cref="BioLang.Table"/>, there or
    /// inside a list or dictionary, becomes its tagged wire value.
    /// </summary>
    /// <typeparam name="T">The value's type.</typeparam>
    /// <param name="value">The value to convert.</param>
    /// <returns>The wire value, or null for null.</returns>
    public static JsonNode? From<T>(T value) => JsonSerializer.SerializeToNode(value, FromOptions);

    private static readonly JsonSerializerOptions FromOptions = new()
    {
        Converters = { new DoubleConverter(), new SingleConverter(), new DecimalConverter(), new UInt64Converter(), new WireValueConverter() },
    };

    // A wire value as JSON text. System.Text.Json writes a whole double as 2,
    // which BioLang reads as an Int, and cannot write NaN or the infinities;
    // here they are 2.0 and {"$float": "NaN"}.
    internal static string ToJson(JsonNode? node)
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            Write(writer, node);
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    // Writes a wire value, as ToJson does, into a writer of the caller's.
    internal static void WriteTo(Utf8JsonWriter writer, JsonNode? node) => Write(writer, node);

    private static void Write(Utf8JsonWriter writer, JsonNode? node)
    {
        switch (node)
        {
            case null:
                writer.WriteNullValue();
                break;
            case JsonObject fields:
                writer.WriteStartObject();
                foreach (var (key, value) in fields)
                {
                    writer.WritePropertyName(key);
                    Write(writer, value);
                }
                writer.WriteEndObject();
                break;
            case JsonArray items:
                writer.WriteStartArray();
                foreach (var item in items) Write(writer, item);
                writer.WriteEndArray();
                break;
            // Parsed JSON (a result, or JsonNode.Parse) keeps its own text: 2.0 stays 2.0.
            case JsonValue value when value.TryGetValue<JsonElement>(out var element):
                element.WriteTo(writer);
                break;
            case JsonValue value when value.TryGetValue<double>(out var number):
                WriteFloat(writer, number);
                break;
            case JsonValue value when value.TryGetValue<float>(out var number):
                WriteSingle(writer, number);
                break;
            case JsonValue value when value.TryGetValue<decimal>(out var number):
                WriteDecimal(writer, number);
                break;
            case JsonValue value when value.TryGetValue<ulong>(out var number):
                WriteUInt64(writer, number);
                break;
            default:
                node.WriteTo(writer);
                break;
        }
    }

    // Each is formatted straight into UTF-8, the shortest text that reads
    // back as the same number, as Utf8JsonWriter would write it.
    private static void WriteFloat(Utf8JsonWriter writer, double number)
    {
        if (!double.IsFinite(number))
        {
            writer.WriteStartObject();
            writer.WriteString("$float", double.IsNaN(number) ? "NaN" : number > 0 ? "Infinity" : "-Infinity");
            writer.WriteEndObject();
            return;
        }
        Span<byte> text = stackalloc byte[64];
        number.TryFormat(text, out var length, "R", CultureInfo.InvariantCulture);
        WriteFraction(writer, text, length);
    }

    // A float's own shortest form: 0.1f is 0.1, not 0.100000001490116.
    private static void WriteSingle(Utf8JsonWriter writer, float number)
    {
        if (!float.IsFinite(number))
        {
            WriteFloat(writer, number);
            return;
        }
        Span<byte> text = stackalloc byte[64];
        number.TryFormat(text, out var length, "R", CultureInfo.InvariantCulture);
        WriteFraction(writer, text, length);
    }

    private static void WriteDecimal(Utf8JsonWriter writer, decimal number)
    {
        Span<byte> text = stackalloc byte[64];
        number.TryFormat(text, out var length, default, CultureInfo.InvariantCulture);
        WriteFraction(writer, text, length);
    }

    // BioLang reads a number with a fraction or an exponent as a Float. The
    // text came from the formatter, so the writer need not check it again.
    private static void WriteFraction(Utf8JsonWriter writer, Span<byte> text, int length)
    {
        if (text[..length].IndexOfAny((byte)'.', (byte)'E', (byte)'e') < 0)
        {
            text[length++] = (byte)'.';
            text[length++] = (byte)'0';
        }
        writer.WriteRawValue(text[..length], skipInputValidation: true);
    }

    private static void WriteUInt64(Utf8JsonWriter writer, ulong number)
    {
        if (number > long.MaxValue)
        {
            throw new ArgumentException($"{number} is too large for a BioLang Int (64-bit signed)");
        }
        writer.WriteNumberValue(number);
    }

    private sealed class DoubleConverter : JsonConverter<double>
    {
        public override double Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) => reader.GetDouble();
        public override void Write(Utf8JsonWriter writer, double value, JsonSerializerOptions options) => WriteFloat(writer, value);
    }

    private sealed class SingleConverter : JsonConverter<float>
    {
        public override float Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) => reader.GetSingle();
        public override void Write(Utf8JsonWriter writer, float value, JsonSerializerOptions options) => WriteSingle(writer, value);
    }

    private sealed class DecimalConverter : JsonConverter<decimal>
    {
        public override decimal Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) => reader.GetDecimal();
        public override void Write(Utf8JsonWriter writer, decimal value, JsonSerializerOptions options) => WriteDecimal(writer, value);
    }

    private sealed class UInt64Converter : JsonConverter<ulong>
    {
        public override ulong Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) => reader.GetUInt64();
        public override void Write(Utf8JsonWriter writer, ulong value, JsonSerializerOptions options) => WriteUInt64(writer, value);
    }
}
