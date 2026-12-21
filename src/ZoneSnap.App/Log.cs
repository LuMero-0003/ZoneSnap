using System.Diagnostics;
using System.IO;

namespace ZoneSnap.App;

internal static class Log
{
    const long MaxBytes = 1024 * 1024;
    static readonly object Gate = new();

    public static string Directory { get; } =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "ZoneSnap");

    static string FilePath => Path.Combine(Directory, "zonesnap.log");

    public static void Write(string message)
    {
        string line = $"{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff} {message}{Environment.NewLine}";
        lock (Gate)
        {
            try
            {
                System.IO.Directory.CreateDirectory(Directory);
                var info = new FileInfo(FilePath);
                if (info.Exists && info.Length > MaxBytes) File.Move(FilePath, FilePath + ".old", overwrite: true);
                File.AppendAllText(FilePath, line);
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                // The log is the last resort for reporting problems; when it cannot be written, the debugger output is all that is left.
                Debug.WriteLine($"log write failed ({ex.Message}): {line}");
            }
        }
    }

    public static void Error(string context, Exception ex) => Write($"ERROR {context}: {ex}");
}
