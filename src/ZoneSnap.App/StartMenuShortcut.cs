using System.IO;
using System.Runtime.InteropServices;

namespace ZoneSnap.App;

/// <summary>Puts ZoneSnap in the Start menu's app list, for the current user.</summary>
internal static class StartMenuShortcut
{
    static string LinkPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "ZoneSnap.lnk");

    /// <summary>Creates the shortcut to the running program. Returns false, after logging, when it could not be made.</summary>
    public static bool Create()
    {
        string? exe = Environment.ProcessPath;
        var shellType = Type.GetTypeFromProgID("WScript.Shell");
        if (exe == null || shellType == null)
        {
            Log.Write("Start menu shortcut not created: the Windows Script Host shell is unavailable");
            return false;
        }

        object? shell = null;
        try
        {
            shell = Activator.CreateInstance(shellType);
            dynamic link = ((dynamic)shell!).CreateShortcut(LinkPath);
            link.TargetPath = exe;
            link.WorkingDirectory = Path.GetDirectoryName(exe);
            link.Description = "화면을 구역으로 나눠 창을 맞춥니다";
            link.Save();
            Marshal.FinalReleaseComObject(link);
            return true;
        }
        catch (Exception e) when (e is COMException or IOException or UnauthorizedAccessException)
        {
            Log.Error("Start menu shortcut not created", e);
            return false;
        }
        finally
        {
            if (shell != null) Marshal.FinalReleaseComObject(shell);
        }
    }
}
