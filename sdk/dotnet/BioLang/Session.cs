using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace BioLang;

/// <summary>What a call gave back: whether it worked, its value in the wire
/// format, what it printed, and the error if it failed.</summary>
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
    : Exception($"{kind}: {message}")
{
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

    public Session()
    {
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
    public Result Eval(string source) => Result.Parse(Native.Take(Native.Eval(Id, source)));

    /// <summary>Calls a builtin, or a function the session defined, with wire values.</summary>
    public Result Call(string function, params JsonNode?[] arguments) =>
        Result.Parse(Native.Take(Native.Call(Id, function, new JsonArray(arguments).ToJsonString())));

    /// <summary>A session variable.</summary>
    public Result Get(string name) => Result.Parse(Native.Take(Native.Get(Id, name)));

    /// <summary>Defines a session variable from a wire value.</summary>
    public Result Set(string name, JsonNode? value) =>
        Result.Parse(Native.Take(Native.Set(Id, name, value?.ToJsonString() ?? "null")));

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

    /// <summary>Runs <see cref="Eval"/> on a worker thread; cancelling the token interrupts it.</summary>
    public async Task<Result> EvalAsync(string source, CancellationToken cancellation = default)
    {
        var id = Id;
        using var registration = cancellation.Register(() => Native.SessionInterrupt(id));
        return await Task.Run(() => Eval(source)).ConfigureAwait(false);
    }

    private ulong Id => _id != 0 ? _id : throw new ObjectDisposedException(nameof(Session));

    public void Dispose()
    {
        if (_id != 0)
        {
            Native.SessionClose(_id);
            _id = 0;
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

    /// <summary>Plain .NET data (numbers, strings, lists, dictionaries) as a wire value.</summary>
    public static JsonNode? From<T>(T value) => JsonSerializer.SerializeToNode(value);
}
