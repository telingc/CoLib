#if SIMULATION
// This partial class is compiled only into disposable loopback installers.
// Drive the real WinForms buttons without opening a browser or using the clipboard.
using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

internal sealed partial class InstallerWindow
{
    protected override bool ShowWithoutActivation { get { return !ShowInTaskbar; } }

    void Snapshot(string name)
    {
        string path = Path.Combine(Setup.Home,name+".png");
        if (File.Exists(path)) return;
        using (var bitmap = new Bitmap(ClientSize.Width,ClientSize.Height))
        {
            using (var full = new Bitmap(Width,Height))
            {
                DrawToBitmap(full,new Rectangle(Point.Empty,Size));
                var start=PointToScreen(Point.Empty);
                using (var g=Graphics.FromImage(bitmap))
                    g.DrawImageUnscaled(full,Left-start.X,Top-start.Y);
            }
            bitmap.Save(path,System.Drawing.Imaging.ImageFormat.Png);
        }
    }

    internal static int ExercisePair()
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        string copied = null;
        int result = 1;
        string gate = Path.Combine(Setup.Home,"activation.txt");
        using (var window = new InstallerWindow(
            challenge=>File.WriteAllText(Path.Combine(Setup.Home,"challenge.txt"),challenge,Release.Utf8),
            text=>copied=text))
        using (var timer = new Timer { Interval=120 })
        {
            window.ShowInTaskbar=false;
            window.Opacity=0;
            bool reuse = File.Exists(Setup.Credentials);
            bool link = File.Exists(Path.Combine(Setup.Home,"link-device.test"));
            var deadline=DateTime.UtcNow.AddSeconds(48);
            timer.Tick += delegate {
                try
                {
                    if (DateTime.UtcNow>=deadline || window.action.Text=="重试" ||
                        window.title.Text=="配对尚未完成") { window.Close(); return; }
                    if (window.title.Text=="连接 CoLib" && window.action.Visible)
                    {
                        window.Snapshot("welcome");
                        if (link) window.alternate.PerformClick();
                        else window.action.PerformClick();
                    }
                    if (link && window.title.Text=="添加这台设备" && window.detail.Visible)
                    {
                        string printed = window.detail.Text.Replace(" ","");
                        string output = Path.Combine(Setup.Home,"device-code.txt");
                        if (printed.Length==10 && !File.Exists(output)) {
                            window.Snapshot("device");
                            File.WriteAllText(output,printed,Release.Utf8);
                        }
                    }
                    if (link && window.action.Text=="确认接入" && window.action.Visible)
                    {
                        if (window.detail.Text!="@conway" || !window.note.Text.Contains("保持登录"))
                            throw new InvalidDataException();
                        window.Snapshot("link");
                        if (File.Exists(gate) && File.ReadAllText(gate)=="confirm") window.action.PerformClick();
                    }
                    if (reuse && window.action.Text=="沿用本机账号" && window.action.Visible)
                    {
                        if (window.detail.Text!="@conway") throw new InvalidDataException();
                        window.Snapshot("returning");
                        window.action.PerformClick();
                    }
                    if (window.title.Text=="核对配对码" && window.detail.Visible)
                    {
                        if (!window.note.Text.Contains("一致")) return;
                        window.Snapshot("pairing");
                    }
                    if (window.action.Text=="确认激活" && window.action.Visible)
                    {
                        if (!window.note.Text.Contains("旧凭据") || !window.detail.Text.StartsWith("@"))
                            throw new InvalidDataException();
                        window.Snapshot("activation");
                        if (!File.Exists(gate)) return;
                        string choice=File.ReadAllText(gate);
                        if (choice=="cancel") { result=0; window.alternate.PerformClick(); }
                        else if (choice=="confirm") window.action.PerformClick();
                    }
                    if (window.title.Text=="安装完成" && window.copy.Visible)
                    {
                        window.Snapshot("installed");
                        window.copy.PerformClick();
                        if (copied=="在标签页打开 CoLib 看板" && window.copy.Text=="已复制" &&
                            window.note.Text.Contains("重启") && window.prompt.Text==copied) result=0;
                        window.action.PerformClick();
                    }
                }
                catch { result=2; window.Close(); }
            };
            timer.Start();
            Application.Run(window);
        }
        return result;
    }
}
#endif
