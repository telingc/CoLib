using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class InstallerWindow : Form
{
    const string Prompt = "在标签页打开 CoLib 看板";
    const string PairHelp = "请检查浏览器中显示的账号是否正确。\n若两边的配对码一致，请在浏览器中确认。";
    readonly Label title = new Label(), note = new Label(), detail = new Label(), receipt = new Label();
    readonly ProgressBar progress = new ProgressBar();
    readonly Button action = new Button(), alternate = new Button(), copy = new Button();
    readonly Panel promptRow = new Panel();
    readonly TextBox prompt = new TextBox();
    readonly CheckBox automatic = new CheckBox();
    readonly Color ink = Color.FromArgb(29,34,43);
    readonly Color muted = Color.FromArgb(83,95,112);
    readonly Color paper = Color.FromArgb(242,245,248);
    readonly Font digits = new Font("Consolas",21F,FontStyle.Bold);
    readonly Font account = new Font("Consolas",12F,FontStyle.Bold);
    readonly Action<string> openPairing, copyText;
    Func<Task> next, other;
    bool installing;

    public InstallerWindow(Action<string> openBrowser = null, Action<string> clipboard = null)
    {
        openPairing = openBrowser ?? OpenBrowser;
        copyText = clipboard ?? Clipboard.SetText;
        SuspendLayout();
        Text = "CoLib";
#if SIMULATION
        Text += "   ·   本地演练";
#endif
        Font = new Font("Microsoft YaHei UI",10F);
        BackColor = Color.White;
        ForeColor = ink;
        AutoScaleDimensions = new SizeF(96,96);
        AutoScaleMode = AutoScaleMode.Dpi;
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(452,352);
        int i=0;
        foreach (string color in new []{"#378663","#4277BC","#D48650","#8961B7"})
            Controls.Add(new Panel { Left=113*i++, Top=0,Width=113,Height=5,BackColor=ColorTranslator.FromHtml(color) });
        Controls.Add(new Label {Text="CoLib",Bounds=new Rectangle(24,21,122,40),Font=new Font("Segoe UI",20F,FontStyle.Bold)});
        Controls.Add(new Label {Text="by Fundamental Fysiks Group",Bounds=new Rectangle(147,35,280,25),
            Font=new Font("Segoe UI",10F), ForeColor=muted, TextAlign=ContentAlignment.TopRight});
        Controls.Add(new Panel {Bounds=new Rectangle(28,74,396,1),BackColor=Color.FromArgb(230,233,237)});
        title.Bounds = new Rectangle(25,91,402,32);
        title.Font = new Font(Font.FontFamily,13F,FontStyle.Bold);
        note.Bounds = new Rectangle(26,128,400,44);
        note.ForeColor = muted;
        note.UseMnemonic = false;
        detail.Bounds = new Rectangle(28,180,396,48);
        detail.TextAlign = ContentAlignment.MiddleCenter;
        detail.BackColor = paper;
        detail.Visible = false;
        progress.Bounds = new Rectangle(28,201,396,6);
        progress.Style = ProgressBarStyle.Marquee;
        progress.Visible = false;
        receipt.Bounds = new Rectangle(26,243,400,30);
        receipt.ForeColor = muted;
        receipt.Font = new Font(Font.FontFamily,9F);
        receipt.Visible = false;
        automatic.Bounds = new Rectangle(29,241,395,28);
        automatic.Font = receipt.Font;
        automatic.ForeColor = muted;
        automatic.Text = "登录 Windows 时和每 4 小时自动检查并更新";
#if SIMULATION
        automatic.Text = "启用模拟自动更新（不会修改系统启动项）";
#endif
        automatic.Checked = !File.Exists(Setup.ProgramPath) || Setup.Automatic;
        automatic.CheckedChanged += delegate {
            if (!Setup.IsUpdater) return;
            try {
                Setup.Automatic = automatic.Checked;
                if (LoginOnly()) note.Text = "系统限制了定时检查，仍会在登录时更新。";
            }
            catch { note.Text = "未能更改登录更新设置，请检查启动目录权限。"; }
        };
        action.Bounds = new Rectangle(238,283,186,42);
        action.FlatStyle = FlatStyle.Flat;
        action.FlatAppearance.BorderSize=0;
        action.BackColor=ink;
        action.ForeColor=Color.White;
        alternate.Bounds = new Rectangle(28,283,186,42);
        alternate.FlatStyle = FlatStyle.Flat;
        alternate.FlatAppearance.BorderColor = Color.FromArgb(218,223,230);
        alternate.BackColor=Color.White;
        action.Click += async delegate { if(next!=null)await next(); };
        alternate.Click += async delegate { if(other!=null)await other(); };

        promptRow.Bounds = detail.Bounds;
        promptRow.Visible = false;
        promptRow.BackColor = paper;
        prompt.ReadOnly = true;
        prompt.Text = Prompt;
        prompt.AccessibleName = "开场白";
        prompt.BorderStyle = BorderStyle.None;
        prompt.BackColor = paper;
        prompt.ForeColor = ink;
        prompt.Bounds = new Rectangle(14,14,274,24);
        copy.Bounds = new Rectangle(298,7,90,34);
        copy.FlatStyle = FlatStyle.Flat;
        copy.FlatAppearance.BorderSize = 0;
        copy.BackColor = Color.White;
        copy.Text = "复制";
        copy.AccessibleName = "复制开场白";
        copy.Click += delegate {
            try { copyText(Prompt); copy.Text = "已复制"; }
            catch (System.Runtime.InteropServices.ExternalException) {
                prompt.Focus();
                prompt.SelectAll();
                copy.Text = "按 Ctrl+C";
            }
        };
        promptRow.Controls.AddRange(new Control[]{prompt,copy});
        Controls.AddRange(new Control[]{title,note,detail,progress,promptRow,receipt,automatic,alternate,action});
        FormClosing += delegate(object sender,FormClosingEventArgs e) {
            if (installing && e.CloseReason==CloseReason.UserClosing) e.Cancel=true;
        };
        Shown += async delegate { await Start(); };
        ResumeLayout();
    }

    static void OpenBrowser(string challenge)
    {
        Process.Start(new ProcessStartInfo(global::Site.Origin+"/join#pair_"+challenge){UseShellExecute=true});
    }

    void Buttons(string primary, Func<Task> main, string second = null, Func<Task> sub = null)
    {
        next=main; other=sub;
        action.Visible = primary!=null;
        action.Text = primary;
        alternate.Left = primary==null ? action.Left : detail.Left;
        alternate.Visible = second!=null;
        alternate.Text = second;
    }

    Task Done() { Close(); return Task.FromResult(true); }

    void ShowAccount(string member)
    {
        detail.Font = account;
        detail.Text = "@" + member;
        detail.Visible = true;
    }

    static bool LoginOnly()
    {
        return Setup.Automatic && File.Exists(UpdateSchedule.Status) && File.ReadAllText(UpdateSchedule.Status)=="login-only";
    }

    async Task Start()
    {
        progress.Visible = detail.Visible = false;
        automatic.Enabled = true;
        if (Setup.CanResume)
        {
            title.Text = "上次安装尚未完成";
            note.Text = "可以继续使用本机保存的激活进度，或打开新的私人邀请。";
            Buttons("继续安装",async delegate { await Apply(Setup.Resume(),false); },"重新配对",ChoosePair);
        }
        else if (Setup.IsUpdater)
        {
            title.Text = "本地组件   v" + Setup.Current;
            note.Text = LoginOnly() ? "系统限制了定时检查，仍会在登录时更新。" : new Uri(global::Site.Origin).Host;
            ShowAccount(Setup.Account);
            Buttons("检查并更新",async delegate { await Apply(null,true); },"关闭",Done);
        }
        else if (Setup.HasAccount)
        {
            title.Text = "已找到本机账号";
            note.Text = "安装或更新时可以沿用本机账号。\n收到新的邀请时，请选择「重新配对」。";
            ShowAccount(Setup.Account);
            Buttons("沿用本机账号",async delegate { await Apply(null,false); },"重新配对",ChoosePair);
        }
        else await ChoosePair();
    }

    Task ChoosePair()
    {
        detail.Visible = false;
        title.Text = "连接 CoLib";
        note.Text = "第一次加入，请使用私人邀请。\n已经在另一台电脑登录，可以授权这台设备。";
        Buttons("使用邀请",Pair,"已有账号",()=>Pair(true));
        return Task.FromResult(true);
    }

    Task Pair() { return Pair(false); }

    async Task Pair(bool device)
    {
        Buttons(null,null,"取消",Done);
        title.Text = device ? "添加这台设备" : "核对配对码";
        string help = device ? "在已登录的看板打开「我的设备 → 添加设备」。\n输入下方配对码并确认，5 分钟内有效。" : PairHelp;
        note.Text = help;
        string proof = Release.Nonce();
        string challenge = Release.Hash(Release.Utf8.GetBytes((device?"device:":"")+proof));
        detail.Font = digits;
        try
        {
            if (device)
            {
                string code = await Task.Run(()=>Release.RequestDevice(challenge));
                if (IsDisposed) return;
                detail.Text = code.Insert(5,"  ");
            }
            else
            {
                detail.Text = challenge.Substring(0,8).ToUpperInvariant().Insert(4,"  ");
                openPairing(challenge);
            }
            detail.Visible = true;
            var until = DateTime.UtcNow.AddMinutes(5);
            while (DateTime.UtcNow < until)
            {
                await Task.Delay(2000);
                if (IsDisposed) return;
                Release.Pairing pairing;
                try { pairing = await Task.Run(()=>Release.Claim(proof,device)); }
                catch (WebException) {
                    if (IsDisposed) return;
                    note.Text="网络连接中断，正在重试…";
                    continue;
                }
                if (IsDisposed) return;
                if (pairing == null) { note.Text=help; continue; }

                string invitation = (device?"cld_":"clp_")+pairing.Member+"_"+proof;
                if (device)
                {
                    title.Text="确认连接账号";
                    note.Text="请核对下方账号。接入后，原设备保持登录。";
                    ShowAccount(pairing.Member);
                    Buttons("确认接入",()=>Apply(invitation,false),"取消",Done);
                }
                else if (pairing.Replaces)
                {
                    // Approval only pairs the browser. No saved ticket, profile
                    // changes or credential rotation until the member opts in.
                    title.Text = "重新接入 CoLib";
                    note.Text = "本机激活成功后，所有设备上的旧凭据都会失效。\n取消后仍可使用原凭据。";
                    ShowAccount(pairing.Member);
                    Buttons("确认激活",()=>Apply(invitation,false),"取消",Done);
                    if (WindowState==FormWindowState.Minimized) WindowState=FormWindowState.Normal;
                    if (ShowInTaskbar) Activate();
                }
                else await Apply(invitation,false);
                return;
            }
            note.Text="确认已超时，请重新配对。";
        }
        catch { if (IsDisposed) return; note.Text="无法完成配对，请检查网络和默认浏览器。"; }
        title.Text="配对尚未完成";
        detail.Visible=false;
        Buttons("重新配对",()=>Pair(device),"返回",Start);
    }

    async Task Apply(string invitation, bool update)
    {
        if (installing) return;
        installing = true;
        bool enable=automatic.Checked;
        automatic.Enabled=false;
        detail.Visible=false;
        progress.Visible=true;
        Buttons(null,null);
        title.Text=update?"正在检查更新":"正在安装 CoLib";
        note.Text="请稍候…";
        try
        {
            bool changed=await Task.Run(()=>Setup.Install(invitation,update,
                text=>BeginInvoke((Action)(()=>note.Text=text))));
            title.Text=changed?(update?"更新完成":"安装完成"):"已经是最新版本";
            if (changed)
            {
                note.Text="重启 Codex 或 Antigravity，在新对话中发送";
                promptRow.Visible=true;
                automatic.Visible=false;
                receipt.Text="@"+Setup.Account+"  ·  v"+Setup.Current;
                receipt.Visible=true;
                if (!update)
                {
                    try { Setup.Automatic=enable; }
                    catch { receipt.Text="未能保存自动更新设置，请在本地更新器中重试。"; }
                }
                if (LoginOnly()) receipt.Text="系统限制了定时检查，仍会在登录时更新。";
            }
            else
            {
                note.Text="本地组件   v"+Setup.Current;
                ShowAccount(Setup.Account);
            }
            Buttons("完成",Done);
        }
        catch (Exception ex)
        {
            title.Text=update?"更新未完成":"安装未完成";
            note.Text=ex is InvalidDataException || ex is InvalidOperationException ? ex.Message :
                "请检查网络、文件权限和是否重复打开了安装器。";
            Buttons("重试",Start,"关闭",Done);
        }
        finally { installing=false;progress.Visible=false;automatic.Enabled=Setup.IsUpdater; }
    }
}
