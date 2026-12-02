using System;
using System.Runtime.Serialization;
using System.Text;
using System.Threading.Tasks;
using Microsoft.Web.WebView2.Core;

namespace DeepSeekFloat
{
    [DataContract]
    internal sealed class ComposerDraft
    {
        [DataMember(Name="status")] internal string Status;
        [DataMember(Name="text")] internal string Text {get;set;}
    }

    internal static class ComposerScripts
    {
        private const string NonText = @"e=>{
const attachment='img,video,audio,[data-slate-void],[data-attachment-id],[data-file-id],[contenteditable=false]';
return Array.from(e.querySelectorAll(attachment)).some(n=>!n.closest('[data-slate-placeholder],[data-slate-zero-width]'))
 || !!(e.closest('form')||e.parentElement)?.querySelector('input[type=file]')?.files?.length;}";
        internal const string ReadText = @"e=>{
if(e.tagName==='TEXTAREA')return e.value;
if(!e.matches('[data-slate-editor=true]'))return e.innerText;
const elements=Array.from(e.children).filter(n=>n.hasAttribute('data-slate-node'));
const text=n=>{const copy=n.cloneNode(true);copy.querySelectorAll('[data-slate-placeholder],[data-slate-zero-width]').forEach(el=>el.remove());return copy.textContent;};
return elements.length?elements.map(text).join('\n'):text(e);}";

        internal static string Editors(ChatClient client,bool genericDeepSeek=false)
        {
            string selector=genericDeepSeek?"textarea,[contenteditable=true]":client.EditorSelector;
            return "Array.from(document.querySelectorAll("+PromptInserter.Json(selector)+
                ")).filter(e=>!e.disabled&&!e.readOnly&&e.getClientRects().length&&getComputedStyle(e).visibility!=='hidden')";
        }

        internal static string DraftScript(ChatClient client)
        {
            return "(()=>{if(!("+client.OriginCheck+@")||window.top!==window)return {status:'wrong-host'};
const editors="+Editors(client)+@";
if(editors.length!==1)return {status:editors.length?'ambiguous':'no-editor'};
if(window.__deepSeekFloatChatMode?.composing)return {status:'busy'};
const e=editors[0];
if(("+NonText+@")(e)||window.__reflexAttachment)return {status:'attachment'};
if(!("+client.HasDraftScript+@")(e))return {status:'empty'};
const text=("+ReadText+@")(e).replace(/\r\n?/g,'\n');
return !text||text.length>"+(SelectionCapture.Limit+2*ModeCatalog.MaxInstruction)+@"?
 {status:'unreadable'}:{status:'text',text};})()";
        }

        internal static async Task<ComposerDraft> ReadDraftAsync(CoreWebView2 core,ChatClient client)
        {
            if(core==null)return new ComposerDraft{Status="loading"};
            try {
                var result=await core.ExecuteScriptAsync(DraftScript(client));
                var draft=ReflexBridge.Parse<ComposerDraft>(Encoding.UTF8.GetBytes(result));
                if(draft!=null&&draft.Status!=null)return draft;
            }catch(Exception){}
            return new ComposerDraft{Status="unreadable"};
        }

        internal static string HasProtectedDraft(ChatClient client,bool includeUncertainAttachment=true)
        {
            return "e=>("+client.HasDraftScript+")(e)||("+NonText+")(e)"+(includeUncertainAttachment?"||!!window.__reflexAttachment":"");
        }

        private static string ActionScript(ChatClient client,string action)
        {
            return "(()=>{if(!("+client.OriginCheck+@")||window.top!==window)return 'wrong-host';
if(document.readyState!=='complete'||window.__deepSeekFloatChatMode?.composing)return 'busy';
const editors="+Editors(client)+@";
if(editors.length!==1)return 'no-editor';
const e=editors[0];
"+action+"})()";
        }

        internal static string NewChat(ChatClient client,bool attachmentsReviewed=false)
        {
            return ActionScript(client,"if(("+HasProtectedDraft(client,false)+@")(e))return 'draft';
if("+(!attachmentsReviewed?"window.__reflexAttachment":"false")+@")return 'review-attachments';
const actions=Array.from(document.querySelectorAll("+PromptInserter.Json(client.NewChatSelector)+@"))
 .filter(button=>!button.disabled&&(button.type!=='submit'||!button.form)&&button.getClientRects().length&&getComputedStyle(button).visibility!=='hidden');
if(actions.length===1){actions[0].click();return 'opened';}
if(actions.length>1)return 'ambiguous';
const home="+PromptInserter.Json(client.Home.AbsoluteUri)+@";
if(location.href===home)return 'already-new';
location.assign(home);
return 'opened';");
        }

        internal static string InsertSnippet(ChatClient client,string snippet)
        {
            return ActionScript(client,"const text="+PromptInserter.Json(snippet)+@";
if(e.tagName==='TEXTAREA'){
 const offset=e.selectionDirection==='backward'?e.selectionStart:e.selectionEnd;
 if(offset===null)return 'no-caret';
 const before=e.value;
 Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set.call(e,before.slice(0,offset)+text+before.slice(offset));
 e.focus({preventScroll:true});
 e.setSelectionRange(offset+text.length,offset+text.length);
 e.dispatchEvent(new Event('input',{bubbles:true}));
 return 'inserted';
}
const selection=getSelection(),node=selection.focusNode,offset=selection.focusOffset;
if(!node||!e.contains(node)||(node.parentElement||e).closest('[contenteditable=false]'))return 'no-caret';
e.focus({preventScroll:true});selection.collapse(node,offset);
return document.execCommand('insertText',false,text)?'inserted':'unreadable';");
        }

        internal static string PasteImage(ChatClient client,string pngBase64)
        {
            return ActionScript(client,"const png=Uint8Array.from(atob("+PromptInserter.Json(pngBase64)+@"),c=>c.charCodeAt(0));
const data=new DataTransfer();
data.items.add(new File([png],'Reflex-screenshot.png',{type:'image/png'}));
const previous=window.__reflexAttachment;
e.focus({preventScroll:true});
const handled=!e.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,cancelable:true,clipboardData:data}));
if(handled){window.__reflexAttachment=true;return 'offered';}
window.__reflexAttachment=previous;
return 'unsupported';");
        }

        internal static string WatchNativeImagePaste(ChatClient client,string token)
        {
            return ActionScript(client,@"if(!document.hasFocus())return 'busy';
e.focus({preventScroll:true});
if(document.activeElement!==e)return 'no-editor';
const mark={id:"+PromptInserter.Json(token)+@",editor:e,url:location.href,received:false};
window.__reflexImagePaste=mark;
const onPaste=event=>{
  if(Array.from(event.clipboardData?.files||[]).some(file=>file.type.startsWith('image/')))mark.received=true;
};
e.addEventListener('paste',onPaste,{capture:true,once:true});
setTimeout(()=>e.removeEventListener('paste',onPaste,true),1500);
return 'ready';");
        }

        internal static string NativeImagePasteState(ChatClient client,string token)
        {
            return "(()=>{if(!("+client.OriginCheck+@")||window.top!==window)return 'invalid';
const mark=window.__reflexImagePaste;
if(!mark||mark.id!=="+PromptInserter.Json(token)+@"||mark.url!==location.href)return 'invalid';
if(mark.received)return 'offered';
return document.hasFocus()&&document.activeElement===mark.editor?'ready':'invalid';})()";
        }

        internal static async Task<string> RunActionAsync(CoreWebView2 core,string script)
        {
            if(core==null)return "loading";
            try{return (await core.ExecuteScriptAsync(script)).Trim('"');}
            catch(Exception){return "unreadable";}
        }

        // Rich modes edit only the previously owned prefix in the first text
        // node. The rest of the editor keeps its DOM, formatting and caret.
        internal const string EditRichPrefix = @"(e,previous,prefix)=>{
const nodes=()=>{
 const walker=document.createTreeWalker(e,NodeFilter.SHOW_TEXT),result=[];
 for(let n=walker.nextNode();n;n=walker.nextNode()){
  if(n.length&&!n.parentElement.closest('[data-slate-placeholder],[data-slate-zero-width],[contenteditable=false]'))result.push(n);
 }
 return result;
};
const before=nodes(),first=before[0];
if(!first||(previous&&!first.data.startsWith(previous)))return false;
const selection=getSelection();
const point=(node,offset)=>{
 let result=0;
 for(const current of before){
  if(current===node)return result+offset;
  result+=current.length;
 }
 return null;
};
const anchor=point(selection.anchorNode,selection.anchorOffset),focus=point(selection.focusNode,selection.focusOffset);
const range=document.createRange();range.setStart(first,0);range.setEnd(first,previous.length);
e.focus({preventScroll:true});selection.removeAllRanges();selection.addRange(range);
const edited=prefix?document.execCommand('insertText',false,prefix):document.execCommand('delete',false);
if(anchor!==null&&focus!==null){
 const remaining=nodes();
 const locate=offset=>{
  offset=prefix.length+Math.max(0,offset-previous.length);
  for(const n of remaining){if(offset<=n.length)return [n,offset];offset-=n.length;}
  const last=remaining[remaining.length-1];return last?[last,last.length]:[e,0];
 };
 const a=locate(anchor),b=locate(focus);selection.setBaseAndExtent(a[0],a[1],b[0],b[1]);
}
return edited;
}";
    }
}
