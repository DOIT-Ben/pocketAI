using System;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;

namespace DeepSeekFloat
{
    internal sealed partial class ChatWindow
    {
        private bool composerAction,pickingScreenshot;

        private ChatClient NextClient()
        {
            int index=Array.IndexOf(ChatClient.All,page.Client);
            return ChatClient.All[(index+1)%ChatClient.All.Length];
        }

        protected override bool ProcessCmdKey(ref Message message,Keys key)
        {
            return QueueComposerShortcut(key)||base.ProcessCmdKey(ref message,key);
        }

        private void ComposerKeyDown(object sender,KeyEventArgs e)
        {
            if(sender==browser&&QueueComposerShortcut(e.KeyData))e.Handled=e.SuppressKeyPress=true;
        }

        private bool QueueComposerShortcut(Keys key)
        {
            if(resourcesDisposed||quitting||ModalOpen||!Visible||!IsHandleCreated||(key&Keys.Modifiers)!=Keys.Control)
                return false;
            var code=key&Keys.KeyCode;
            if(code==Keys.N){
                BeginInvoke(new Action(async delegate{await OpenNewChat();}));
                return true;
            }
            if(code!=Keys.Tab&&(code<Keys.D1||code>Keys.D4))return false;
            var client=code==Keys.Tab?NextClient():ChatClient.All[(int)(code-Keys.D1)];
            BeginInvoke(new Action(async delegate {
                if(!composerAction)await SwitchClient(client);
            }));
            return true;
        }

        private bool IsCurrentComposerPage(ClientPage owner)
        {
            return !resourcesDisposed&&!quitting&&!ModalOpen&&page==owner&&!owner.View.IsDisposed;
        }

        private async Task<CoreWebView2> ReadyComposer(ChatClient client)
        {
            var owner=page;
            if(owner.Client!=client)return null;
            for(int step=0;step<40&&IsCurrentComposerPage(owner);step++) {
                if(owner.Navigated&&!owner.ParkedHome&&!initializing)return owner.View.CoreWebView2;
                if(owner.Error!=null)return null;
                await Task.Delay(100);
            }
            return null;
        }

        private async Task TransferDraftToNextClient()
        {
            if(composerAction||resourcesDisposed||quitting||ModalOpen||initializing)return;
            composerAction=true;
            try {
                var source=page;
                var core=browser.CoreWebView2;
                var navigation=source.NavigationId;
                var generation=source.Generation;
                string url=core==null?null:core.Source;
                var draft=await ComposerScripts.ReadDraftAsync(core,source.Client);
                if(!IsCurrentComposerPage(source)||source.NavigationId!=navigation||source.Generation!=generation||core==null||core.Source!=url)return;
                if(draft.Status!="text"){
                    ComposerNotice(draft.Status=="empty"?"当前客户端没有待发送的文字草稿。":draft.Status=="attachment"?
                        "当前草稿含有附件，请在原客户端处理。":"当前草稿无法安全读取，请检查输入框。");
                    return;
                }

                var next=NextClient();
                await SwitchClient(next);
                var destination=await ReadyComposer(next);
                if(destination==null){ComposerNotice("目标客户端尚未就绪，原草稿已保留。");return;}
                string result=await PromptInserter.InsertAsync(destination,draft.Text,null,next);
                ComposerNotice(result=="filled"?"已带入文字。原客户端的草稿仍可继续编辑。":
                    result=="draft"?"目标已有草稿。两边的原稿均保留。":"未能确认填入。请检查目标输入框，原草稿仍在原客户端。");
            } finally { composerAction=false; }
        }

        internal async Task<string> ContinueQuickAnswer(ChatClient client,string prompt,Uri conversation)
        {
            if(composerAction||resourcesDisposed||quitting||ModalOpen||initializing)return "busy";
            composerAction=true;
            try {
                ShowChatAt(captureWakeTarget());
                if(page.Client!=client)await SwitchClient(client);
                var core=await ReadyComposer(client);
                if(core==null)return "loading";
                if(conversation==null)return await PromptInserter.InsertAsync(core,prompt,null,client);
                if(core.Source==conversation.AbsoluteUri)return "continued";

                var owner=page;
                string original=core.Source;
                ulong navigation=owner.NavigationId;
                var draft=await ComposerScripts.ReadDraftAsync(core,client);
                if(!IsCurrentComposerPage(owner)||owner.NavigationId!=navigation||core.Source!=original)return "busy";
                if(draft.Status!="empty")return draft.Status=="text"||draft.Status=="attachment"?"draft":"unreadable";
                var completion=new TaskCompletionSource<bool>();
                EventHandler<CoreWebView2NavigationCompletedEventArgs> finished=delegate(object sender,CoreWebView2NavigationCompletedEventArgs e) {
                    if(core.Source==conversation.AbsoluteUri)completion.TrySetResult(e.IsSuccess);
                };
                core.NavigationCompleted+=finished;
                try {
                    core.Navigate(conversation.AbsoluteUri);
                    await Task.WhenAny(completion.Task,Task.Delay(6000));
                    return completion.Task.IsCompleted&&completion.Task.Result&&IsCurrentComposerPage(owner)?"continued":"unreadable";
                } finally { core.NavigationCompleted-=finished; }
            } catch(InvalidOperationException) {return "unreadable";}
            finally {composerAction=false;}
        }

        private async Task OpenNewChat()
        {
            if(composerAction||resourcesDisposed||quitting||ModalOpen||initializing)return;
            composerAction=true;
            try {
                var owner=page;
                var core=browser.CoreWebView2;
                string source=core==null?null:core.Source;
                string result=await ComposerScripts.RunActionAsync(core,ComposerScripts.NewChat(owner.Client));
                if(result=="review-attachments"){
                    if(MessageBox.Show(this,"请确认当前对话没有待发送的附件，再打开新对话。","新建对话",MessageBoxButtons.OKCancel,MessageBoxIcon.Question,MessageBoxDefaultButton.Button2)!=DialogResult.OK)return;
                    if(!IsCurrentComposerPage(owner)||core.Source!=source)return;
                    result=await ComposerScripts.RunActionAsync(core,ComposerScripts.NewChat(owner.Client,true));
                }
                if(result=="draft")ComposerNotice("请先处理待发送的草稿或附件，再新建对话。");
                else if(result!="opened"&&result!="already-new")ComposerNotice("当前页面暂时无法新建对话，请先打开官网聊天页。");
            } finally {composerAction=false;}
        }

        private void ShowPromptSnippets()
        {
            if(resourcesDisposed||quitting||ModalOpen)return;
            var menu=new TrayMenu(dpiScale);
            menu.AddAction("按表格输出",async delegate{await InsertSnippet("请按表格输出。");});
            menu.AddAction("只给命令和结论",async delegate{await InsertSnippet("请只给命令和结论。");});
            foreach(var command in customCommands) {
                var item=command;
                menu.AddAction(item.Name,async delegate{await InsertSnippet(item.Instruction);});
            }
            menu.AddDivider();
            menu.AddAction("管理快捷指令",delegate{ShowSettingsPage("commands");});
            TrackTitleMenu(menu,chatModeButton);
            menu.Show(chatModeButton,new Point(0,chatModeButton.Height));
        }

        private async Task InsertSnippet(string text)
        {
            if(composerAction||resourcesDisposed||quitting||ModalOpen||initializing)return;
            composerAction=true;
            try {
                string result=await ComposerScripts.RunActionAsync(browser.CoreWebView2,ComposerScripts.InsertSnippet(page.Client,text));
                if(result!="inserted")ComposerNotice("请先将光标放到输入框，再插入快捷指令。");
                else RequestComposerFocus();
            } finally {composerAction=false;}
        }

        private void ShowOpacityMenu()
        {
            if(resourcesDisposed||quitting||ModalOpen)return;
            var menu=new TrayMenu(dpiScale);
            foreach(int value in new[]{100,85,70}) {
                int percent=value;
                menu.AddAction(percent+"%",delegate{SaveOpacity(percent);}).Checked=settings.OpacityPercent==percent;
            }
            TrackTitleMenu(menu,chatModeButton);
            menu.Show(chatModeButton,new Point(0,chatModeButton.Height));
        }

        private void SaveOpacity(int percent)
        {
            var next=settings.Clone();
            next.OpacityPercent=percent;
            try{next.Save();}
            catch(Exception error){
                if(!Preferences.IsStorageFailure(error))throw;
                ComposerNotice("不透明度未能保存，请重试。");return;
            }
            settings=next;ApplyWindowOpacity(percent);
        }

        private void ApplyWindowOpacity(int percent)
        {
            double opacity=WindowSettings.NormalizeOpacity(percent)/100d;
            if(Opacity==opacity)return;
            Opacity=opacity;
            if(smoothFrame!=null)smoothFrame.InvalidateTheme();
        }

        private async void CaptureScreenshot()
        {
            if(pickingScreenshot||composerAction||capturing||resourcesDisposed||quitting||ModalOpen)return;
            var pointer=Cursor.Position;
            var owner=page;
            int generation=owner.Generation;
            ulong navigation=owner.NavigationId;
            var originalCore=owner.View.CoreWebView2;
            string original=owner.Navigated&&!owner.ParkedHome&&originalCore!=null?originalCore.Source:null;
            byte[] png;
            pickingScreenshot=true;
            try{
                using(var overlay=new ScreenshotOverlay(Screen.FromPoint(pointer).Bounds))png=overlay.Pick();
            }catch(ArgumentException){ComposerNotice("截图区域过大，请尝试较小的屏幕或区域。");return;}
            catch(System.Runtime.InteropServices.ExternalException){ComposerNotice("未能截取当前屏幕，请重试。");return;}
            catch(OutOfMemoryException){ComposerNotice("截图未能完成，请尝试较小的区域。");return;}
            finally{pickingScreenshot=false;}
            if(png==null||!IsCurrentComposerPage(owner)||owner.Generation!=generation||owner.NavigationId!=navigation)return;

            composerAction=true;
            try{
                ShowChatAt(WakeTarget.At(pointer));
                var core=await ReadyComposer(owner.Client);
                if(core==null||!IsCurrentComposerPage(owner)||(original!=null&&core.Source!=original)){
                    ComposerNotice("聊天页未就绪或已变化，请回到要提问的对话再截图。");return;
                }
                string result=owner.Client==ChatClient.Qianwen||owner.Client==ChatClient.Kimi
                    ? await ComposerScripts.RunActionAsync(core,ComposerScripts.PasteImage(owner.Client,Convert.ToBase64String(png)))
                    : await PasteScreenshotUsingClipboard(owner,core,png);
                ComposerNotice(result=="offered"?"已交给官网粘贴，请检查附件后手动发送。":"未能确认图片粘贴，请检查附件或使用官网的附件入口。");
            } finally {composerAction=false;}
        }

        private async Task<string> PasteScreenshotUsingClipboard(ClientPage owner,CoreWebView2 core,byte[] png)
        {
            const string key="{\"key\":\"v\",\"code\":\"KeyV\",\"windowsVirtualKeyCode\":86,\"nativeVirtualKeyCode\":86,\"modifiers\":2,";
            string address=core.Source,token=Guid.NewGuid().ToString("N");
            Func<bool> current=()=>IsCurrentComposerPage(owner)&&Native.GetForegroundWindow()==Handle&&core.Source==address;
            if(!current())return "busy";
            string state=ComposerScripts.NativeImagePasteState(owner.Client,token);
            if(await ComposerScripts.RunActionAsync(core,ComposerScripts.WatchNativeImagePaste(owner.Client,token))!="ready")return "busy";
            using(var bytes=new MemoryStream(png))
            using(var bitmap=new Bitmap(bytes)) {
                var data=new DataObject();data.SetImage(bitmap);
                return await SelectionCapture.WithTemporaryClipboardAsync(data,current,async delegate(Func<bool> clipboardCurrent) {
                    try{
                        if(await ComposerScripts.RunActionAsync(core,state)!="ready"||!clipboardCurrent())return "busy";
                        await core.CallDevToolsProtocolMethodAsync("Input.dispatchKeyEvent",key+"\"type\":\"rawKeyDown\"}");
                        await core.CallDevToolsProtocolMethodAsync("Input.dispatchKeyEvent",key+"\"type\":\"keyUp\"}");
                        for(int retry=0;retry<12&&current();retry++){
                            var result=await ComposerScripts.RunActionAsync(core,state);
                            if(result!="ready")return result;
                            await Task.Delay(25);
                        }
                    }catch(InvalidOperationException){}
                    catch(System.Runtime.InteropServices.ExternalException){}
                    return "unreadable";
                });
            }
        }

        private void ComposerNotice(string message)
        {
            if(resourcesDisposed||quitting||!IsHandleCreated||!Visible)return;
            clientButton.AccessibleDescription=message;
            tips.Show(message,clientButton,0,clientButton.Height,4500);
        }
    }
}
