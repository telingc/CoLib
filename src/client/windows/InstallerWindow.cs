using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed class InstallerWindow : Form
{
    readonly Label title = new Label(), note = new Label(), code = new Label();
    readonly ProgressBar progress = new ProgressBar();
    readonly Button action = new Button(), alternate = new Button();
    readonly CheckBox automatic = new CheckBox();
    bool installing;
    bool updating;
    Func<Task> next, other;
    readonly Color ink = Color.FromArgb(32,41,56);
    readonly Color muted = Color.FromArgb(83,95,116);

    public InstallerWindow()
    {
        Text = "CoLib";
#if SIMULATION
        Text += "   ·   本地演练";
#endif
        Font = new Font("Microsoft YaHei UI",10F);
        BackColor = Color.White;
        ForeColor = ink;
        AutoScaleMode = AutoScaleMode.Dpi;
        AutoScaleDimensions = new SizeF(96,96);
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(434,346);
        int i=0;
        foreach (string color in new []{"#378663","#4277BC","#D48650","#8961B7"})
            Controls.Add(new Panel { Left=109*i++, Top=0,Width=109,Height=6,BackColor=ColorTranslator.FromHtml(color) });
        Controls.Add(new Label {Text="CoLib",Bounds=new Rectangle(26,24,122,37),Font=new Font("Segoe UI",20F,FontStyle.Bold)});
        Controls.Add(new Label {Text="by Fundamental Fysiks Group",Bounds=new Rectangle(141,39,264,25),
            Font=new Font("Segoe UI",10F), ForeColor=muted, TextAlign=ContentAlignment.TopRight});
        title.Bounds = new Rectangle(27,83,380,32);
        title.Font = new Font(Font.FontFamily,13F,FontStyle.Bold);
        note.Bounds = new Rectangle(28,121,380,52);
        note.ForeColor = muted;
        code.Bounds = new Rectangle(27,171,380,50);
        code.TextAlign = ContentAlignment.MiddleCenter;
        code.Font = new Font("Consolas",21F,FontStyle.Bold);
        code.BackColor = Color.FromArgb(242,245,249);
        progress.Bounds = new Rectangle(30,195,374,6);
        progress.Style = ProgressBarStyle.Marquee;
        automatic.Bounds = new Rectangle(29,231,382,28);
        automatic.Font = new Font(Font.FontFamily,9F);
        automatic.ForeColor = muted;
        automatic.Text = "每天首次登录 Windows 时检查并安装更新";
#if SIMULATION
        automatic.Text = "启用模拟自动更新（不会修改系统启动项）";
#endif
        automatic.Checked = !File.Exists(Setup.ProgramPath) || Setup.Automatic;
        automatic.CheckedChanged += delegate {
            if (!Setup.IsUpdater) return;
            try { Setup.Automatic = automatic.Checked; }
            catch { note.Text = "未能更改登录更新设置，请检查启动目录权限。"; }
        };
        action.Bounds = new Rectangle(228,276,178,43);
        action.FlatStyle = FlatStyle.Flat;
        action.FlatAppearance.BorderSize=0;
        action.BackColor=ink;action.ForeColor=Color.White;
        alternate.Bounds = new Rectangle(28,276,187,43);
        alternate.FlatStyle = FlatStyle.Flat;
        alternate.FlatAppearance.BorderColor = Color.FromArgb(218,223,230);
        alternate.BackColor=Color.White;
        action.Click += async delegate { if(next!=null)await next(); };
        alternate.Click += async delegate { if(other!=null)await other(); };
        Controls.AddRange(new Control[]{title,note,code,progress,automatic,action,alternate});
        FormClosing += delegate(object sender,FormClosingEventArgs e) { if (installing && e.CloseReason==CloseReason.UserClosing) e.Cancel=true; };
        Shown += async delegate { await Start(); };
    }

    void Buttons(string primary, Func<Task> main, string second = null, Func<Task> sub = null)
    {
        next=main; other=sub;
        action.Visible = primary!=null;
        action.Text = primary;
        alternate.Visible = second!=null;
        alternate.Text = second;
    }
    Task Done() { Close(); return Task.FromResult(true); }

    async Task Start()
    {
        progress.Visible = code.Visible = false;
        automatic.Enabled = true;
        if (Setup.CanResume)
        {
            title.Text = "上次安装尚未完成";
            note.Text = "可以继续使用本机保存的激活进度，或打开新的私人邀请。";
            Buttons("继续安装",async delegate { await Apply(Setup.Resume(),false); },"重新配对",Pair);
        }
        else if (Setup.IsUpdater)
        {
            title.Text = "本地组件   v" + Setup.Current;
            note.Text = "@" + Setup.Account + "   ·   " + new Uri(global::Site.Origin).Host;
            Buttons("检查并更新",async delegate { await Apply(null,true); },"关闭",Done);
        }
        else if (Setup.HasAccount)
        {
            title.Text = "本机账号   @" + Setup.Account;
            note.Text = "收到新的邀请时请选择重新配对。升级或修复组件可以直接沿用本机账号。";
            Buttons("沿用本机账号",async delegate { await Apply(null,false); },"重新配对",Pair);
        }
        else await Pair();
    }

    async Task Pair()
    {
        Buttons("取消",Done);
        title.Text = "核对配对码";
        note.Text = "请在浏览器确认成员和配对码。只有两边一致时才允许接入。";
        code.Visible=true;
        string proof=Release.Nonce();
        string challenge=Release.Hash(Release.Utf8.GetBytes(proof));
        code.Text=challenge.Substring(0,8).ToUpperInvariant().Insert(4,"  ");
        try
        {
            Process.Start(new ProcessStartInfo(global::Site.Origin+"/join#pair_"+challenge){UseShellExecute=true});
            for (int i=0; i<150; i++)
            {
                await Task.Delay(2000);
                if (IsDisposed)return;
                string id;
                try { id=await Task.Run(()=>Release.Claim(proof)); }
                catch(WebException) { note.Text="网络连接中断，正在重试…"; continue; }
                if (IsDisposed)return;
                if (id != null) { await Apply("clp_"+id+"_"+proof,false); return; }
            }
            note.Text="确认已超时，请重新配对。";
        }
        catch { note.Text="无法完成配对，请检查网络和默认浏览器。"; }
        title.Text="配对尚未完成";
        code.Visible=false;
        Buttons("重新配对",Pair,"关闭",Done);
    }

    async Task Apply(string invitation, bool update)
    {
        if (installing) return;
        installing = true;
        updating=update;
        bool enable=automatic.Checked;
        automatic.Enabled=false;
        code.Visible=false;progress.Visible=true;
        Buttons(null,null);
        title.Text=update?"正在检查更新":"正在安装 CoLib";
        note.Text="请稍候…";
        try
        {
            bool changed=await Task.Run(()=>Setup.Install(invitation,update,
                text=>BeginInvoke((Action)(()=>note.Text=text))));
            title.Text=changed?(update?"更新完成":"安装完成"):"已经是最新版本";
            note.Text="@"+Setup.Account+"  ·  v"+Setup.Current+
                (changed?"\n重启客户端，在新对话中输入「打开 CoLib 看板」。":"");
            if (!update)
            {
                try {Setup.Automatic=enable;}
                catch {note.Text="安装成功，未能保存自动更新设置。请在本地更新器中重试。";}
            }
            Buttons("完成",Done);
        }
        catch (Exception ex)
        {
            title.Text=updating?"更新未完成":"安装未完成";
            note.Text=ex is InvalidDataException || ex is InvalidOperationException ? ex.Message :
                "请检查网络、文件权限和是否重复打开了安装器。";
            Buttons("重试",Start,"关闭",Done);
        }
        finally { installing=false;progress.Visible=false;automatic.Enabled=Setup.IsUpdater; }
    }
}
