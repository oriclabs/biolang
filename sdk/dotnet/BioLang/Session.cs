using System.Buffers;
using System.Collections;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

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
    internal static Result Parse(ReadOnlySpan<byte> json)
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
            return Native.Take(call(Id));
        }
    }

    // Before the first native call, wherever that is.
    static Session() => Native.FindLibrary();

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
        ReadOnlyMemory<byte> json;
        try
        {
            json = Wire.ToJson(writer =>
            {
                writer.WriteStartArray();
                foreach (var argument in arguments) Wire.WriteTo(writer, argument);
                writer.WriteEndArray();
            });
        }
        catch (ArgumentException e)
        {
            return Refused(e);
        }
        catch (OutOfMemoryException e)
        {
            return TooLarge("The value is", e);
        }
        return Run(id => Native.Call(id, function, json.Span));
    }

    // A value with no wire form fails the call, as BioLang's own refusals do.
    private static Result Refused(ArgumentException e) => new(false, null, "", "ArgumentError", e.Message);

    // .NET's own limits: 2 GB for one buffer and 1,073,741,791 characters for
    // one string, whatever memory there is.
    internal static Result TooLarge(string what, Exception e) =>
        new(false, null, "", "MemoryError",
            $"{what} larger than .NET can hold or than the memory left ({e.Message}). "
            + "Give BioLang the path of a file, and take the part of the result you need.");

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

    // The bundled packages this session has imported for the package methods
    // (Packages.g.cs), each under a private name, __bl_apis, so the session's
    // own variables cannot clash with it.
    private readonly HashSet<string> _importedPackages = [];

    // This session, once it has imported the package; the first call imports it.
    private Session Imported(string package)
    {
        lock (_importedPackages)
        {
            if (!_importedPackages.Contains(package))
            {
                Returned(Eval($"import \"{package}\" as {Alias(package)}"));
                _importedPackages.Add(package);
            }
        }
        return this;
    }

    /// <summary>The private name a package is imported under: <c>_</c> doubled and
    /// <c>-</c> written <c>_h</c>, so no two package names share one (<c>a-b</c> and
    /// <c>a_b</c> did).</summary>
    internal static string Alias(string package) => "__bl_" + package.Replace("_", "__").Replace("-", "_h");

    internal JsonNode? CallPackage(string package, string function, JsonNode?[] arguments) =>
        Returned(Imported(package).Call($"{Alias(package)}.{function}", arguments));

    internal IReadOnlyList<string> PackageFunctions(string package)
    {
        var alias = Alias(package);
        var value = Returned(Imported(package).Eval($"{alias} |> keys() |> filter(|k| type({alias}[k]) == \"Function\")"));
        return value is JsonArray names ? [.. names.Select(n => n?.GetValue<string>() ?? "")] : [];
    }

    /// <summary>
    /// A BioLang package by name: one installed with <c>bl install</c>, one in
    /// <c>./packages</c>, a bundled one (<c>apis</c>), or one registered with
    /// <see cref="RegisterPackage"/>. It is imported the first time one of its
    /// functions is called.
    /// </summary>
    /// <exception cref="ArgumentException">When the name is not a package name.</exception>
    public Package Use(string name)
    {
        if (!System.Text.RegularExpressions.Regex.IsMatch(name, "^[a-z][a-z0-9_-]{0,63}$"))
        {
            throw new ArgumentException(
                $"'{name}' is not a package name: lowercase letters, digits, '_' and '-', starting with a letter",
                nameof(name));
        }
        return new Package(this, name);
    }

    /// <summary>
    /// Registers a package bundle, a whole package as JSON: its name, version,
    /// the BioLang it needs, the capabilities it declares and its modules'
    /// sources. <see cref="Use"/> and <c>import</c> then find it by name, and
    /// its code runs with only the capabilities it declares. Registering the
    /// same name again replaces it. The value is the package's name; a bundle
    /// that is not valid, or needs a newer BioLang, fails with kind
    /// <c>PackageError</c>.
    /// </summary>
    public Result RegisterPackage(string bundle)
    {
        Result result;
        try
        {
            result = Run(id => Native.RegisterPackage(id, bundle));
        }
        catch (EntryPointNotFoundException)
        {
            return new(false, null, "", "PackageError", "this BioLang library is older than package bundles (1.10)");
        }
        if (result.Ok && result.Value?.GetValue<string>() is { } name)
        {
            // Registered again, the code is new: import it afresh.
            lock (_importedPackages) _importedPackages.Remove(name);
        }
        return result;
    }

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
        ReadOnlyMemory<byte> json;
        try
        {
            json = Wire.ToJson(writer => Wire.WriteTo(writer, value));
        }
        catch (ArgumentException e)
        {
            return Refused(e);
        }
        catch (OutOfMemoryException e)
        {
            return TooLarge("The value is", e);
        }
        return Run(id => Native.Set(id, name, json.Span));
    }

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
    /// Releases every value sent out by handle in a result: a batch of variants
    /// or reads from <c>StreamTake</c>, an array or an object. Returns how many it
    /// released, and passes over those that were released before.
    /// </summary>
    public int ReleaseAll(JsonNode? value)
    {
        var id = Id;
        switch (value)
        {
            case JsonArray items:
                return items.Sum(ReleaseAll);
            case JsonObject held when held["$handle"] is JsonValue handle && handle.TryGetValue(out ulong n):
                return Native.HandleRelease(id, n) == 0 ? 1 : 0;
            case JsonObject fields:
                return fields.Sum(field => ReleaseAll(field.Value));
            default:
                return 0;
        }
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
/// <remarks>
/// A .NET double or float is a BioLang Float even when it is whole: 1.0 goes
/// as <c>1.0</c>, not <c>1</c>, and NaN and the infinities as
/// <c>{"$float": "NaN"}</c> and so on.
/// </remarks>
public static class Wire
{
    /// <summary>
    /// The letters of a DNA, RNA or protein value inside a result, such as a
    /// record of <c>FindOrfs</c>: <c>Wire.Letters(orf["protein"])</c>. A string
    /// is given as it is.
    /// </summary>
    /// <param name="sequence">The value.</param>
    /// <exception cref="ArgumentException">It is neither a sequence nor a string.</exception>
    public static string Letters(JsonNode? sequence)
    {
        var value = sequence is JsonObject { Count: 1 } tagged
            ? tagged["$dna"] ?? tagged["$rna"] ?? tagged["$protein"]
            : sequence;
        return value is JsonValue text && text.TryGetValue<string>(out var letters)
            ? letters
            : throw new ArgumentException($"not a sequence: {sequence?.ToJsonString() ?? "null"}", nameof(sequence));
    }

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
    /// A double, float or decimal stays a Float even when whole, and NaN and the
    /// infinities go tagged; a ulong above <see cref="long.MaxValue"/> throws
    /// <see cref="ArgumentException"/>, as a BioLang Int is 64-bit signed.
    /// A <see cref="BioLang.Dna"/>, <see cref="BioLang.Rna"/>,
    /// <see cref="BioLang.Protein"/> or <see cref="BioLang.Table"/>, there or
    /// inside a list or dictionary, becomes its tagged wire value.
    /// An array or list of numbers, strings or booleans is copied and written to
    /// JSON in one pass when it is sent, with no node for each element.
    /// </summary>
    /// <typeparam name="T">The value's type.</typeparam>
    /// <param name="value">The value to convert.</param>
    /// <returns>The wire value, or null for null.</returns>
    public static JsonNode? From<T>(T value)
    {
        if (value is null) return null;
        if (value is JsonNode node) return node;
        if (value is string text) return JsonValue.Create(text);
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
        Converters =
        {
            new DoubleConverter(), new SingleConverter(), new DecimalConverter(), new UInt64Converter(),
            new TextConverter(), new WireValueConverter(), new ColumnListConverter(), new ColumnTableConverter(),
        },
    };

    // JSON text as the C interface takes it: UTF-8 that ends with a NUL.
    internal static ReadOnlyMemory<byte> ToJson(Action<Utf8JsonWriter> write)
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            write(writer);
        }
        buffer.Write([(byte)0]);
        return buffer.WrittenMemory;
    }

    // Writes a wire value. System.Text.Json writes a whole double as 2, which
    // BioLang reads as an Int, and cannot write NaN or the infinities; here
    // they are 2.0 and {"$float": "NaN"}.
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
                WriteElement(writer, element);
                break;
            case JsonValue value when value.TryGetValue<string>(out var text):
                WriteText(writer, text);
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

    // Utf8JsonWriter refuses a text of more than 166,666,666 characters, which
    // is less than a human chromosome. A long one is written here in pieces.
    private const int LongText = 100_000_000;

    private static void WriteText(Utf8JsonWriter writer, string text)
    {
        if (text.Length <= LongText)
        {
            writer.WriteStringValue(text);
            return;
        }
        const int size = 1 << 20;
        var json = new ArrayBufferWriter<byte>(text.Length + 2);
        var piece = new ArrayBufferWriter<byte>(size + 2);
        using var pieces = new Utf8JsonWriter(piece);
        json.Write("\""u8);
        for (int start = 0, length; start < text.Length; start += length)
        {
            length = Math.Min(size, text.Length - start);
            // A pair of surrogates is one character and stays in one piece.
            if (start + length < text.Length && char.IsHighSurrogate(text[start + length - 1])) length--;
            piece.ResetWrittenCount();
            pieces.Reset();
            pieces.WriteStringValue(text.AsSpan(start, length));
            pieces.Flush();
            json.Write(piece.WrittenSpan[1..^1]); // without its quotes
        }
        json.Write("\""u8);
        writer.WriteRawValue(json.WrittenSpan, skipInputValidation: true);
    }

    private static void WriteElement(Utf8JsonWriter writer, JsonElement element)
    {
        try
        {
            element.WriteTo(writer);
        }
        catch (ArgumentException) when (element.ValueKind == JsonValueKind.String && element.GetString()!.Length > LongText)
        {
            // Refused for its length, before anything was written.
            WriteText(writer, element.GetString()!);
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

    // A column copied into a typed array, so writing it boxes nothing.
    private abstract class Column
    {
        public abstract int Count { get; }
        public abstract void Write(Utf8JsonWriter writer, int index);

        public static Column Of(IEnumerable values) => TryOf(values) ?? new Objects(values.Cast<object?>().ToArray());

        public static Column? TryOf(IEnumerable values) => values switch
        {
            IEnumerable<double> doubles => new Doubles(doubles.ToArray()),
            IEnumerable<float> floats => new Singles(floats.ToArray()),
            IEnumerable<long> longs => new Longs(longs.ToArray()),
            IEnumerable<int> ints => new Longs(ints.Select(i => (long)i).ToArray()),
            IEnumerable<string?> strings => new Strings(strings.ToArray()),
            IEnumerable<bool> bools => new Bools(bools.ToArray()),
            _ => null,
        };

        private sealed class Doubles(double[] values) : Column
        {
            public override int Count => values.Length;
            public override void Write(Utf8JsonWriter writer, int index) => WriteFloat(writer, values[index]);
        }

        private sealed class Singles(float[] values) : Column
        {
            public override int Count => values.Length;
            public override void Write(Utf8JsonWriter writer, int index) => WriteSingle(writer, values[index]);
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
                if (values[index] is { } text) WriteText(writer, text);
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
                    case JsonNode node: Wire.Write(writer, node); break;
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

    private sealed class TextConverter : JsonConverter<string>
    {
        public override string? Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) => reader.GetString();
        public override void Write(Utf8JsonWriter writer, string value, JsonSerializerOptions options) => WriteText(writer, value);
        public override void WriteAsPropertyName(Utf8JsonWriter writer, string value, JsonSerializerOptions options) =>
            writer.WritePropertyName(value);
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

// bl_handle_release is declared here rather than with the rest of the C
// interface in Native.cs; the class is partial, so it is the same Native.
internal static partial class Native
{
    [LibraryImport(Library, EntryPoint = "bl_handle_release")]
    internal static partial int HandleRelease(ulong session, ulong handle);

    // Not in a library older than 1.10: calling it then throws
    // EntryPointNotFoundException, which RegisterPackage turns into a result.
    [LibraryImport(Library, EntryPoint = "bl_register_package", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr RegisterPackage(ulong session, string bundle);
}

/// <summary>
/// A BioLang package in a session, from <see cref="Session.Use"/>: an
/// installed package, a bundled one (<c>apis</c>) or a registered bundle.
/// </summary>
public sealed class Package
{
    private readonly Session _session;

    internal Package(Session session, string name)
    {
        _session = session;
        Name = name;
    }

    /// <summary>The package's name.</summary>
    public string Name { get; }

    /// <summary>
    /// Calls one of the package's functions with wire values; the first call
    /// imports the package.
    /// </summary>
    /// <exception cref="BioLangException">When the call fails.</exception>
    public JsonNode? Call(string function, params JsonNode?[] arguments) =>
        _session.CallPackage(Name, function, arguments);

    /// <summary>The package's function names.</summary>
    public IReadOnlyList<string> Functions() => _session.PackageFunctions(Name);

    /// <inheritdoc/>
    public override string ToString() => $"<BioLang package {Name}>";
}
