using System;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.WinForms;
namespace DeepSeekFloat
{
    internal static class ComposerFocus
    {
        internal static readonly string Script = ScriptFor(ChatClient.DeepSeek);

        internal static string ScriptFor(ChatClient client)
        {
            return "(()=>{if(!("+client.OriginCheck+@")||window.top!==window)return 'wrong-host';
if(!document.hasFocus())return 'not-active';
const editors="+ComposerScripts.Editors(client)+@".filter(e=>!e.closest('[inert],[aria-hidden=true],[aria-disabled=true],[aria-readonly=true]')&&getComputedStyle(e).visibility!=='collapse');
if(editors.length!==1)return 'no-editor';
const editor=editors[0],active=document.activeElement;
if(active===editor)return 'focused';
if(active?.closest('input,textarea,select,[contenteditable=true],[contenteditable=plaintext-only]'))return 'occupied';
editor.focus({preventScroll:true});
return document.activeElement===editor?'focused':'not-focused';})()";
        }

        internal static async Task<string> TryFocusAsync(WebView2 view, ChatClient client, Func<bool> current)
        {
            try {
                var core = view.CoreWebView2;
                if (core == null) return "loading";
                var owner = view.FindForm();
                if (owner == null) return "cancelled";
                string script = client == ChatClient.DeepSeek ? Script : ScriptFor(client);
                string result = "not-active";
                for (int i = 0; i < 8; i++) {
                    await Task.Delay(i == 0 ? 80 : 200);
                    if (!current() || owner.IsDisposed || !owner.IsHandleCreated || owner.WindowState == FormWindowState.Minimized ||
                        view.IsDisposed || !view.Enabled || !view.Visible) return "cancelled";
                    bool viewFocused = view.ContainsFocus;
                    if (!viewFocused && owner.ActiveControl != view) return "cancelled";
                    // WebView2 can briefly have no native keyboard focus while
                    // the owner still has it selected as the active control.
                    if (!viewFocused || Native.GetForegroundWindow() != owner.Handle) {
                        result = "not-active";
                        continue;
                    }
                    result = (await core.ExecuteScriptAsync(script)).Trim('"');
                    if (result == "focused" || result == "wrong-host" || result == "occupied") return result;
                }
                return result;
            } catch (Exception) { return "unavailable"; }
        }
    }
}
