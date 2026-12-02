using System;
using System.Drawing;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
namespace DeepSeekFloat
{
    internal sealed class QuickAnswerWindow : Form
    {
        private readonly Panel header=new Panel();
        private readonly Label caption=new Label {BackColor=PanelTheme.Back};
        private readonly Label selectionPreview=new Label {BackColor=PanelTheme.Back};
        private readonly Label message=new Label {BackColor=PanelTheme.Back};
        private readonly PanelButton[] actions;
        private readonly PanelButton retry=new PanelButton("登录后继续");
        private readonly PanelButton continueMain=new PanelButton("转入主小窗");
        private readonly ChatWindow main;
        private readonly ChromeButton close=new ChromeButton("close","关闭划词浮窗");
        private readonly Timer expiry=new Timer { Interval=20000 };
        private readonly float scale;
        private readonly Point anchor;
        private readonly ChatClient client;
        private string text,ownDraft;
        private ChatModeDefinition pendingAction;
        private WebView2 view;
        private Task<bool> loading;
        private bool busy,disposed,filled;
        private int focusVersion;
        internal bool Expanded { get; private set; }
        internal QuickAnswerWindow(string text,Point anchor,ChatWindow main)
        {
            this.main=main;
            client=ChatClient.Selected();
            this.text=text;this.anchor=anchor;
            using(var g=Graphics.FromHwnd(IntPtr.Zero))scale=g.DpiX/96f;
            Text=Brand.Name+" 划词浮窗";AutoScaleMode=AutoScaleMode.None;
            KeyPreview=true;KeyDown+=delegate(object sender,KeyEventArgs e) { if(e.KeyCode==Keys.Escape) { e.Handled=true;Close(); } };
            Deactivate+=delegate{focusVersion++;};
            FormBorderStyle=FormBorderStyle.None;ShowInTaskbar=false;TopMost=true;BackColor=PanelTheme.Back;
            Font=PanelTheme.TextFont();
            header.BackColor=PanelTheme.Back;
            var modes=ChatModes.Quick;
            actions=new PanelButton[modes.Length];
            for(int i=0;i<modes.Length;i++){
                var mode=modes[i];
                var button=new PanelButton(mode.Name){Ghost=true,AccessibleName=mode.Name};
                button.Click+=async delegate{await Request(mode);};
                actions[i]=button;header.Controls.Add(button);
            }
            retry.Click+=async delegate{await Request(pendingAction);};
            continueMain.Click+=async delegate{await ContinueInMain();};
            close.Click+=delegate { Close(); };
            caption.Text="划词 · "+client.Name;caption.ForeColor=PanelTheme.Ink;caption.TextAlign=ContentAlignment.MiddleLeft;
            caption.MouseDown+=delegate(object s,MouseEventArgs e) { if(Expanded && e.Button==MouseButtons.Left) { Native.ReleaseCapture();Native.SendMessage(Handle,0xA1,new IntPtr(2),IntPtr.Zero); } };
            selectionPreview.Text=text.Replace('\r',' ').Replace('\n',' ');selectionPreview.AutoEllipsis=true;selectionPreview.ForeColor=PanelTheme.Muted;
            selectionPreview.TextAlign=ContentAlignment.MiddleLeft;
            message.TextAlign=ContentAlignment.MiddleLeft;message.ForeColor=PanelTheme.Muted;message.Font=PanelTheme.TextFont(PanelTheme.CaptionSize);
            header.Controls.AddRange(new Control[]{caption,close});
            Controls.AddRange(new Control[]{header,selectionPreview,message,retry,continueMain});
            expiry.Tick+=delegate { if(!Expanded)Close(); };expiry.Start();
            Resize+=delegate { LayoutPopup(); };
            Size=new Size(Math.Min(S(56+actions.Length*76),Screen.FromPoint(anchor).WorkingArea.Width),S(44));Place();LayoutPopup();
        }
        private int S(int value) { return (int)Math.Round(value*scale); }
        protected override bool ShowWithoutActivation { get { return !Expanded; } }
        protected override CreateParams CreateParams { get { var p=base.CreateParams;p.ExStyle|=0x80;return p; } }
        protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e);int corner=2;Native.DwmSetWindowAttribute(Handle,33,ref corner,4); }
        private void Place()
        {
            var area=Screen.FromPoint(anchor).WorkingArea;
            int x=Math.Max(area.Left,Math.Min(anchor.X+S(12),area.Right-Width));
            int y=anchor.Y+S(18);if(y+Height>area.Bottom)y=anchor.Y-Height-S(12);
            Location=new Point(x,Math.Max(area.Top,Math.Min(y,area.Bottom-Height)));
        }
        private void LayoutPopup()
        {
            header.SetBounds(0,0,ClientSize.Width,S(44));
            caption.Visible=Expanded;
            int start=Expanded?S(110):S(8),available=Math.Max(1,ClientSize.Width-start-S(42));
            if(Expanded)caption.SetBounds(S(12),0,start-S(16),S(44));
            for(int i=0;i<actions.Length;i++){
                int left=start+available*i/actions.Length;
                int width=available*(i+1)/actions.Length-available*i/actions.Length-S(4);
                actions[i].SetBounds(left,S(7),Math.Max(1,width),S(30));
            }
            close.SetBounds(ClientSize.Width-S(36),S(7),S(28),S(30));
            selectionPreview.Visible=message.Visible=retry.Visible=Expanded;
            continueMain.Visible=Expanded&&main!=null;
            selectionPreview.SetBounds(S(12),S(44),Math.Max(0,ClientSize.Width-S(24)),S(30));
            message.SetBounds(S(12),S(74),Math.Max(0,ClientSize.Width-S(24)),S(28));
            retry.SetBounds(S(12),S(103),S(120),S(28));
            continueMain.SetBounds(ClientSize.Width-S(132),S(103),S(120),S(28));
            if(view!=null)view.SetBounds(S(4),S(138),Math.Max(0,ClientSize.Width-S(8)),Math.Max(0,ClientSize.Height-S(142)));
        }
        private void Expand()
        {
            if(Expanded)return;Expanded=true;expiry.Stop();
            var area=Screen.FromPoint(anchor).WorkingArea;
            Size=new Size(Math.Min(S(440),area.Width),Math.Min(S(540),area.Height));
            view=new DeferredFocusWebView {AccessibleName="独立划词问答",DefaultBackgroundColor=PanelTheme.Back};
            Controls.Add(view);LayoutPopup();Place();
        }
        private async Task<bool> LoadWebsite()
        {
            try {
                var environment=await CoreWebView2Environment.CreateAsync(null,ChatClient.UserDataDirectory);
                if(disposed)return false;
                await client.InitializeView(view,environment);
                if(disposed)return false;
                var core=view.CoreWebView2;core.Settings.AreHostObjectsAllowed=false;core.Settings.IsWebMessageEnabled=false;core.Settings.AreDevToolsEnabled=false;
                core.NavigationStarting+=delegate(object s,CoreWebView2NavigationStartingEventArgs e) { Uri uri;if(!Uri.TryCreate(e.Uri,UriKind.Absolute,out uri)||uri.Scheme!="https")e.Cancel=true; };
                core.NewWindowRequested+=delegate(object s,CoreWebView2NewWindowRequestedEventArgs e) { e.Handled=true;Uri uri;if(Uri.TryCreate(e.Uri,UriKind.Absolute,out uri)&&uri.Scheme=="https")core.Navigate(e.Uri); };
                var loaded=new TaskCompletionSource<bool>();
                core.NavigationCompleted+=delegate(object s,CoreWebView2NavigationCompletedEventArgs e) { loaded.TrySetResult(e.IsSuccess); };
                core.Navigate(client.Home.AbsoluteUri);
                if(await Task.WhenAny(loaded.Task,Task.Delay(20000))!=loaded.Task)return false;
                if(!await loaded.Task)return false;
                await Task.Delay(1000);return !disposed;
            }catch(Exception) { return false; }
        }
        private async Task Request(ChatModeDefinition action)
        {
            if(busy||disposed||text==null||action==null)return;
            if(filled){message.Text="继续提问可直接使用下方对话框";return;}
            busy=true;pendingAction=action;Expand();retry.Enabled=continueMain.Enabled=false;
            Activate();Native.SetForegroundWindow(Handle);
            if(Native.GetForegroundWindow()==Handle)view.Focus();
            int version=focusVersion;
            message.Text="正在准备独立问答…";
            try {
                if(loading==null)loading=LoadWebsite();
                if(!await loading) { if(!disposed) { message.Text="页面未打开，点击继续重试";loading=null; }return; }
                if(disposed)return;
                string prompt=PromptInserter.Compose(text,action);
                var result=await PromptInserter.InsertAsync(view.CoreWebView2,prompt,ownDraft,client);
                if(disposed)return;
                if(result=="no-editor" || result=="wrong-host") { message.Text="请在下方登录，再点继续";return; }
                if(result=="draft") { message.Text="下方已有草稿，请处理后继续";return; }
                if(result!="filled") { message.Text="填入未完成，请重试";return; }
                ownDraft=prompt;
                // Filling a draft never sends. The user clicks send on the page below.
                filled=true;
                message.Text="请求已填入，请在下方点击发送";
                retry.Text="已填入";
                await ComposerFocus.TryFocusAsync(view,client,delegate {
                    return !disposed&&version==focusVersion;
                });
            }catch(Exception) { if(!disposed)message.Text="问答未完成，可在下方继续"; }
            finally {busy=false;if(!disposed){retry.Enabled=!filled;continueMain.Enabled=true;}}
        }

        private async Task ContinueInMain()
        {
            if(busy||disposed||main==null||pendingAction==null)return;
            busy=true;continueMain.Enabled=false;
            if(view!=null)view.Enabled=false;
            try {
                var core=view==null?null:view.CoreWebView2;
                string source=core==null?null:core.Source;
                var draft=await ComposerScripts.ReadDraftAsync(core,client);
                if(disposed)return;
                if(draft.Status!="text"&&draft.Status!="empty"){
                    message.Text="请先在浮窗中处理草稿或附件，再转入。";
                    return;
                }
                string prompt=draft.Status=="text"?draft.Text:PromptInserter.Compose(text,pendingAction);
                Uri conversation=draft.Status=="empty"?client.Continuation(core.Source):null;
                string result=await main.ContinueQuickAnswer(client,prompt,conversation);
                if(disposed)return;
                if(result=="filled"||result=="continued"){
                    var remaining=await ComposerScripts.ReadDraftAsync(core,client);
                    if(disposed)return;
                    if(core.Source==source&&remaining.Status==draft.Status&&remaining.Text==draft.Text){Close();return;}
                    message.Text="主小窗已接收。浮窗内容有变化，仍保留在此处。";return;
                }
                message.Text=result=="draft"?"主小窗已有草稿，请处理后重试。":"主小窗暂时无法接收，划词内容仍在此处。";
            }catch(InvalidOperationException){if(!disposed)message.Text="转入未完成，划词内容仍在此处。";}
            finally {busy=false;if(!disposed){continueMain.Enabled=true;if(view!=null)view.Enabled=true;}}
        }
        protected override void WndProc(ref Message m)
        {
            if(m.Msg==0x21&&!Expanded) { m.Result=new IntPtr(3);return; }
            if(m.Msg==0x84&&Expanded) {
                var p=PointToClient(new Point((short)(m.LParam.ToInt64()&0xffff),(short)(m.LParam.ToInt64()>>16)));int edge=S(5);
                bool l=p.X<edge,r=p.X>=ClientSize.Width-edge,t=p.Y<edge,b=p.Y>=ClientSize.Height-edge;
                int hit=t?(l?13:r?14:12):b?(l?16:r?17:15):l?10:r?11:0;
                if(hit!=0) { m.Result=new IntPtr(hit);return; }
            }
            base.WndProc(ref m);
        }
        protected override void Dispose(bool disposing)
        {
            if(disposing&&!disposed) { disposed=true;text=null;ownDraft=null;expiry.Stop();expiry.Dispose();if(view!=null)view.Dispose(); }
            base.Dispose(disposing);
        }
    }
}
