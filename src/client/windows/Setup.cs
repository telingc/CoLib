using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Windows.Forms;
using System.Threading.Tasks;

internal static class Setup
{
#if SIMULATION
    internal static readonly string Home = Release.Utf8.GetString(Convert.FromBase64String(Site.LabHome));
#else
    internal static readonly string Home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
#endif
    internal static readonly string State = Path.Combine(Home, ".colib");
    internal static readonly string Root = Path.Combine(State, "updater");
    internal static readonly string Credentials = Path.Combine(State, "credentials.json");
    internal static readonly string Installed = Path.Combine(State, "installation.json");
    internal static readonly string ProgramPath = Path.Combine(Root, "CoLib-Setup.exe");
    static readonly string ResumePath = Path.Combine(Root, "resume.dat");
    static readonly string LastCheck = Path.Combine(Root, "last-check.txt");
    static readonly string Today = DateTime.Now.ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture);
    internal static bool IsUpdater { get { return String.Equals(Application.ExecutablePath, ProgramPath, StringComparison.OrdinalIgnoreCase); } }
    internal static bool CanResume { get { return File.Exists(ResumePath) && File.GetLastWriteTimeUtc(ResumePath) > DateTime.UtcNow.AddDays(-1); } }
    internal static bool HasAccount { get { return File.Exists(Credentials); } }
    internal static string Current { get { return Release.ReadField(Installed, "version"); } }
    internal static string Account { get { return Release.ReadField(Credentials, "member_id"); } }

    static string Shortcut
    {
        get
        {
#if SIMULATION
            return Path.Combine(Root, "simulate-login.enabled");
#else
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Startup), "CoLib Update.lnk");
#endif
        }
    }

    internal static bool Automatic
    {
        get { return File.Exists(Shortcut); }
        set
        {
            if (!value)
            {
                if (File.Exists(Shortcut)) File.Delete(Shortcut);
                UpdateSchedule.Sync();
                return;
            }
            if (!File.Exists(ProgramPath)) throw new InvalidOperationException("请先完成安装。");
#if SIMULATION
            File.WriteAllText(Shortcut, "Simulation only", Release.Utf8);
#else
            // A visible, per-user Startup shortcut. No service or privileged task.
            var type = Type.GetTypeFromProgID("WScript.Shell");
            dynamic shell = Activator.CreateInstance(type);
            dynamic shortcut = shell.CreateShortcut(Shortcut);
            shortcut.TargetPath = ProgramPath;
            shortcut.Arguments = "--auto";
            shortcut.WorkingDirectory = Root;
            shortcut.Description = "CoLib 登录时和每四小时检查本地组件更新";
            shortcut.Save();
#endif
            UpdateSchedule.Sync();
        }
    }

    internal static string Resume()
    {
        return Release.Utf8.GetString(ProtectedData.Unprotect(File.ReadAllBytes(ResumePath),
            Release.Utf8.GetBytes(Site.Origin), DataProtectionScope.CurrentUser));
    }
    static void RunInstaller(string stage, bool update)
    {
        string system = Environment.GetFolderPath(Environment.SpecialFolder.System);
        var args = "-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File \"" + Path.Combine(stage,"install.ps1") + "\"";
        if (update) args += " -UpdateOnly";
#if SIMULATION
        args += " -HomeDir \"" + Home + "\" -Client Both -CodexMode Skill";
#endif
        var start = new ProcessStartInfo(Path.Combine(system, @"WindowsPowerShell\v1.0\powershell.exe"), args);
        start.WorkingDirectory = stage;
        start.UseShellExecute = false;
        start.CreateNoWindow = true;
        start.RedirectStandardOutput = true;
        start.RedirectStandardError = true;
        start.EnvironmentVariables["PSModulePath"] = Path.Combine(system, @"WindowsPowerShell\v1.0\Modules");
        using (var child = Process.Start(start))
        {
            var output = child.StandardOutput.ReadToEndAsync();
            var errors = child.StandardError.ReadToEndAsync();
            // Let a slow plugin install finish its rollback before retrying.
            child.WaitForExit();
            Task.WaitAll(output, errors);
            if (child.ExitCode != 0)
            {
                string hint = "请确认客户端已安装、网络可用，然后重试。";
                // Never echo arbitrary child output, file paths or credentials.
                string reason = errors.Result;
                if (reason.Contains("Codex")) hint = "请检查 Codex CLI 和现有 CoLib 插件配置。";
                if (reason.Contains("邀请已")) hint = "邀请已失效，请向管理员重新申请。";
                if (reason.Contains("未检测到客户端")) hint = "请先安装并打开一次 Codex 或 Antigravity。";
                throw new InvalidOperationException("安装未完成。" + hint);
            }
        }
    }

    internal static bool Install(string invitation, bool update, Action<string> progress)
    {
        Directory.CreateDirectory(Root);
        using (var sync = new FileStream(Path.Combine(Root,"install.lock"),FileMode.OpenOrCreate,
                    FileAccess.ReadWrite,FileShare.None,4096,FileOptions.DeleteOnClose))
        {
            if (HasAccount && Release.ReadField(Credentials, "url").TrimEnd('/') != Site.Origin)
                throw new InvalidOperationException("本机已连接其他小组，未更改配置。");
            if (invitation != null && HasAccount &&
                !invitation.StartsWith("clp_" + Account + "_", StringComparison.Ordinal) &&
                !invitation.StartsWith("cld_" + Account + "_", StringComparison.Ordinal))
                throw new InvalidOperationException("本机是其他成员的账号，未更改配置。请切换系统用户。");
            if (invitation == null && !HasAccount)
                throw new InvalidOperationException("请先打开管理员发来的私人邀请。");
            progress("正在验证组件签名…");
            bool demo = false;
#if SIMULATION
            demo = !update && String.IsNullOrEmpty(Current);
#endif
            Release release = Release.Latest(demo);
            string current = Current;
            if (!String.IsNullOrEmpty(current))
            {
                int move = new Version(release.VersionText).CompareTo(new Version(current));
                if (move < 0) throw new InvalidDataException("已拒绝旧版本，现有安装未改变。");
                if (update && move == 0) return false;
            }
            string stage = Path.Combine(Root,"install-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(stage);
            try
            {
                progress("正在准备 v" + release.VersionText + "…");
                release.Extract(stage);
                if (invitation != null)
                {
                    File.WriteAllText(Path.Combine(stage,"invitation.txt"),invitation,Release.Utf8);
                    File.WriteAllBytes(ResumePath,ProtectedData.Protect(Release.Utf8.GetBytes(invitation),
                        Release.Utf8.GetBytes(Site.Origin), DataProtectionScope.CurrentUser));
                }
                progress("正在配置本机的共学助手…");
                RunInstaller(stage, update);
                if (Current != release.VersionText) throw new InvalidDataException("没有收到安装完成回执。");
                if (!IsUpdater)
                {
                    string tmp = Path.Combine(stage,"verified.exe");
                    File.Copy(Application.ExecutablePath,tmp);
                    if (File.Exists(ProgramPath)) File.Replace(tmp,ProgramPath,null);
                    else File.Move(tmp,ProgramPath);
                }
                if (File.Exists(ResumePath)) File.Delete(ResumePath);
                return true;
            }
            finally
            {
                foreach (string name in new[]{"invitation.txt","client.json","install.ps1","verified.exe"})
                    File.Delete(Path.Combine(stage,name));
                Directory.Delete(stage);
            }
        }
    }

    static int AutomaticUpdate(bool periodic)
    {
        if (!IsUpdater || !Automatic || !HasAccount || !File.Exists(Installed)) return 0;
        // A periodic tick must not be suppressed by a successful login
        // check on the same calendar day. Keep old login receipts readable.
        if (!periodic)
        {
            if (!File.Exists(UpdateSchedule.Status) || File.ReadAllText(UpdateSchedule.Status)!="periodic")
                UpdateSchedule.Sync();
            if (File.Exists(LastCheck) && File.ReadAllText(LastCheck).StartsWith(Today+" ok ",StringComparison.Ordinal)) return 0;
        }
        try
        {
            bool changed = Install(null,true, delegate(string text){});
            File.WriteAllText(LastCheck,Today+" ok "+Current+(changed?" updated":" current"),Release.Utf8);
            return 0;
        }
        catch
        {
            File.WriteAllText(LastCheck,Today+" failed",Release.Utf8);
            return 1;
        }
    }

    [STAThread]
    public static int Main(string[] args)
    {
        ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
        try
        {
#if SIMULATION
            if (!File.Exists(Path.Combine(Home, ".colib-simulation")) || !new Uri(Site.Origin).IsLoopback) return 3;
            if (args.Length == 1 && args[0] == "--exercise-pair")
                return InstallerWindow.ExercisePair();
            if (args.Length == 1 && args[0] == "--verify-update")
            {
                Install(null,true,delegate(string text){});
                return 0;
            }
#endif
            if (args.Length == 1 && args[0] == "--auto") return AutomaticUpdate(false);
            if (args.Length == 1 && args[0] == UpdateSchedule.Argument) return AutomaticUpdate(true);
            if (args.Length == 1 && args[0] == "--sync-schedule" && IsUpdater && HasAccount && File.Exists(Installed))
                return UpdateSchedule.Sync() ? 0 : 1;
            if (args.Length != 0) return 2;
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new InstallerWindow());
            return 0;
        }
        catch (Exception)
        {
            if (args.Length == 0) MessageBox.Show("无法读取安装状态，请先检查用户目录和网络。","CoLib");
            return 1;
        }
    }
}
