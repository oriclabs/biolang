using System.Runtime.InteropServices;

namespace BioLang;

/// <summary>
/// The C interface in crates/bl-ffi/include/biolang.h. Only this file and
/// <see cref="Session"/> touch native memory; every string the library returns
/// is copied and freed in <see cref="Take"/>.
/// </summary>
internal static partial class Native
{
    private const string Library = "biolang";

    /// <summary>
    /// The library's file name in the NuGet package BioLang.Native.win-x64
    /// (runtimes/win-*/native/biolang_native.dll). Windows file names ignore
    /// case, so a native biolang.dll would replace the managed BioLang.dll
    /// wherever a build copies both into one folder, as a build for a runtime
    /// identifier (<c>dotnet publish -r win-x64</c>, a MAUI or WinUI app) does.
    /// </summary>
    private const string WindowsLibrary = "biolang_native";

    /// <summary>
    /// Says where "biolang" is found on this platform. <see cref="Session"/>'s
    /// static constructor calls it, before anything here does. It is not this
    /// class's own static constructor: the methods below are native calls, and
    /// the runtime of iOS apps (Mono, compiled ahead of time) makes the first
    /// one without running it, and then finds no library.
    /// </summary>
    internal static void FindLibrary()
    {
        // On iOS the engine is a static library linked into the app itself
        // (BioLang.Native.ios.targets in the BioLang.Native.ios package links
        // it), so the library "biolang" is the app's own executable. Mac
        // Catalyst reports IsIOS too, but no package carries it.
        if (OperatingSystem.IsIOS() && !OperatingSystem.IsMacCatalyst())
        {
            SetResolver((name, _, _) =>
                name == Library ? NativeLibrary.GetMainProgramHandle() : IntPtr.Zero);
        }
        // On Windows the package's library is biolang_native.dll. Without it
        // (a C library build named biolang.dll, say), .NET looks for
        // "biolang" as usual.
        else if (OperatingSystem.IsWindows())
        {
            SetResolver((name, assembly, searchPath) =>
                name == Library && NativeLibrary.TryLoad(WindowsLibrary, assembly, searchPath, out var handle)
                    ? handle
                    : IntPtr.Zero);
        }
    }

    /// <summary>
    /// Sets how "biolang" is found, unless the program has already set a
    /// resolver for this assembly (to load a library at a path of its own
    /// choosing); then the program's resolver decides.
    /// </summary>
    private static void SetResolver(DllImportResolver resolver)
    {
        try
        {
            NativeLibrary.SetDllImportResolver(typeof(Native).Assembly, resolver);
        }
        catch (InvalidOperationException)
        {
        }
    }

    [LibraryImport(Library, EntryPoint = "bl_version")]
    internal static partial IntPtr Version();

    [LibraryImport(Library, EntryPoint = "bl_interface_version")]
    internal static partial uint InterfaceVersion();

    [LibraryImport(Library, EntryPoint = "bl_session_open")]
    internal static partial ulong SessionOpen();

    [LibraryImport(Library, EntryPoint = "bl_session_close")]
    internal static partial int SessionClose(ulong session);

    [LibraryImport(Library, EntryPoint = "bl_session_set_output")]
    internal static partial int SessionSetOutput(ulong session, IntPtr callback, IntPtr context);

    [LibraryImport(Library, EntryPoint = "bl_session_interrupt")]
    internal static partial int SessionInterrupt(ulong session);

    [LibraryImport(Library, EntryPoint = "bl_eval", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Eval(ulong session, string source);

    [LibraryImport(Library, EntryPoint = "bl_call", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Call(ulong session, string name, ReadOnlySpan<byte> arguments);

    [LibraryImport(Library, EntryPoint = "bl_get", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Get(ulong session, string name);

    [LibraryImport(Library, EntryPoint = "bl_set", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Set(ulong session, string name, ReadOnlySpan<byte> value);

    [LibraryImport(Library, EntryPoint = "bl_string_free")]
    internal static partial void StringFree(IntPtr text);

    /// <summary>Reads the result JSON the library returned, then frees it.</summary>
    internal static unsafe Result Take(IntPtr text)
    {
        if (text == IntPtr.Zero)
        {
            throw new InvalidOperationException("the BioLang library returned no result");
        }
        try
        {
            return Result.Parse(MemoryMarshal.CreateReadOnlySpanFromNullTerminated((byte*)text));
        }
        // ArgumentException: longer than a span can be (2 GB).
        catch (Exception e) when (e is OutOfMemoryException or ArgumentException)
        {
            return Session.TooLarge("The result is", e);
        }
        finally
        {
            StringFree(text);
        }
    }
}
