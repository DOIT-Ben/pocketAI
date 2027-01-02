//! Single source of truth for the four supported official web clients and
//! their DOM composer focus / draft-safe prompt injection scripts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientDef {
    pub id: &'static str,
    pub name: &'static str,
    pub home: &'static str,
    pub origin: &'static str,
    pub editor_selector: &'static str,
    pub rich_editor: bool,
    pub has_draft_js: &'static str,
}

const DEFAULT_HAS_DRAFT: &str =
    "e=>e.tagName==='TEXTAREA'?e.value.length>0:!!(e.textContent.trim().length||e.querySelector('img,[contenteditable=false]'))";

const QIANWEN_HAS_DRAFT: &str =
    "e=>{const c=e.cloneNode(true);c.querySelectorAll('[data-slate-placeholder],[data-slate-zero-width]').forEach(n=>n.remove());return !!(c.textContent.trim().length||c.querySelector('img,[contenteditable=false],[data-slate-void]'));}";

pub const ALL: [ClientDef; 4] = [
    ClientDef {
        id: "deepseek",
        name: "DeepSeek",
        home: "https://chat.deepseek.com/",
        origin: "https://chat.deepseek.com",
        editor_selector:
            r#"textarea#chat-input,textarea[placeholder*="发送消息"],#chat-input[contenteditable=true]"#,
        rich_editor: false,
        has_draft_js: DEFAULT_HAS_DRAFT,
    },
    ClientDef {
        id: "doubao",
        name: "豆包",
        home: "https://www.doubao.com/chat/",
        origin: "https://www.doubao.com",
        editor_selector:
            r#".tiptap.ProseMirror[contenteditable="true"],textarea[data-testid="chat_input_input"]"#,
        rich_editor: true,
        has_draft_js: DEFAULT_HAS_DRAFT,
    },
    ClientDef {
        id: "qianwen",
        name: "千问",
        home: "https://www.qianwen.com/",
        origin: "https://www.qianwen.com",
        editor_selector: "[contenteditable=true][role=textbox][data-slate-editor=true]",
        rich_editor: true,
        has_draft_js: QIANWEN_HAS_DRAFT,
    },
    ClientDef {
        id: "kimi",
        name: "Kimi",
        home: "https://www.kimi.com/",
        origin: "https://www.kimi.com",
        editor_selector: ".chat-input-editor[contenteditable=true][role=textbox]",
        rich_editor: true,
        has_draft_js: DEFAULT_HAS_DRAFT,
    },
];

pub fn find(id: &str) -> Option<&'static ClientDef> {
    ALL.iter().find(|c| c.id == id)
}

pub fn find_or_default(id: &str) -> &'static ClientDef {
    find(id).unwrap_or(&ALL[0])
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn json_opt(value: Option<&str>) -> String {
    match value {
        Some(v) => json_str(v),
        None => "null".to_string(),
    }
}

fn editors_js(client: &ClientDef, allow_generic_deepseek: bool) -> String {
    let selector = if allow_generic_deepseek && client.id == "deepseek" {
        "textarea,[contenteditable=true]"
    } else {
        client.editor_selector
    };
    format!(
        "Array.from(document.querySelectorAll({})).filter(e=>!e.disabled&&!e.readOnly&&e.getClientRects().length&&getComputedStyle(e).visibility!=='hidden')",
        json_str(selector)
    )
}

const READ_TEXT_JS: &str = r#"e=>{
if(e.tagName==='TEXTAREA')return e.value;
if(typeof e.matches!=='function'||!e.matches('[data-slate-editor=true]'))return e.innerText;
const els=Array.from(e.children).filter(n=>n.hasAttribute('data-slate-node'));
const txt=n=>{const c=n.cloneNode(true);c.querySelectorAll('[data-slate-placeholder],[data-slate-zero-width]').forEach(x=>x.remove());return c.textContent;};
return els.length?els.map(txt).join('\n'):txt(e);}"#;

const NON_TEXT_ATTACHMENT_JS: &str = r#"e=>{
const att='img,video,audio,[data-slate-void],[data-attachment-id],[data-file-id],[contenteditable=false]';
return Array.from(e.querySelectorAll(att)).some(n=>!n.closest('[data-slate-placeholder],[data-slate-zero-width]'))
 || Array.from((e.closest('form')||e.parentElement)?.querySelectorAll('input[type=file]')||[]).some(f=>f.files?.length);}"#;

/// Focus the client's unique visible composer if focus is not already on another editable field.
/// Returns one of: "focused" | "occupied" | "no-editor" | "wrong-host" | "not-focused".
pub fn focus_composer_script(client: &ClientDef) -> String {
    let origin = json_str(client.origin);
    let editors = editors_js(client, false);
    format!(
        r#"(()=>{{
if(location.origin!=={origin}||window.top!==window)return 'wrong-host';
const editors=({editors}).filter(e=>!e.closest('[inert],[aria-hidden=true],[aria-disabled=true],[aria-readonly=true]')&&getComputedStyle(e).visibility!=='collapse');
if(editors.length!==1)return 'no-editor';
const editor=editors[0],active=document.activeElement;
if(active===editor)return 'focused';
if(active&&active.closest&&active.closest('input,textarea,select,[contenteditable=true],[contenteditable=plaintext-only]'))return 'occupied';
editor.focus({{preventScroll:true}});
return document.activeElement===editor?'focused':'not-focused';
}})()"#
    )
}

/// Draft-safe prompt injection: NEVER sends automatically and NEVER overwrites a user draft.
/// Only replaces content when the composer is empty OR still holds an unmodified draft
/// previously inserted by pocketAI (`previous_owned`, or any valid untouched `window.__pocketDraft`
/// when `replace_any_owned` is true for isolated sidecar bridge dispatches).
/// Returns one of: "filled" | "draft" | "no-editor" | "ambiguous" | "wrong-host" | "busy" | "failed".
pub fn insert_prompt_script(
    client: &ClientDef,
    prompt: &str,
    previous_owned: Option<&str>,
    replace_any_owned: bool,
) -> String {
    let origin = json_str(client.origin);
    let text_json = json_str(prompt);
    let prev_json = json_opt(previous_owned);
    let replace_any = if replace_any_owned { "true" } else { "false" };
    let editors = editors_js(client, true);
    let has_draft = client.has_draft_js;
    let fill_rich = FILL_RICH_EDITOR_JS.replace("{READ_TEXT_JS}", READ_TEXT_JS);
    format!(
        r#"(()=>{{
if(location.origin!=={origin}||window.top!==window)return 'wrong-host';
const text={text_json},previous={prev_json},replaceAny={replace_any};
const editors={editors};
if(!editors.length)return 'no-editor';
if(editors.length!==1)return 'ambiguous';
const read={READ_TEXT_JS};
const hasDraft=e=>({has_draft})(e);
const e=editors[0],old=read(e);
const owned=window.__pocketDraft;
const attachments=({NON_TEXT_ATTACHMENT_JS})(e);
const isOwned=!!(!attachments&&owned&&owned.element?.deref?.()===e&&owned.url===location.href&&owned.actual===old&&owned.valid&&((previous!==null&&owned.prompt===previous)||replaceAny));
if(attachments||(hasDraft(e)&&!isOwned))return 'draft';
if(owned){{owned.valid=false;if(owned.revoke)owned.revoke();}}
e.focus({{preventScroll:true}});
if(e.tagName==='TEXTAREA'){{
 const setter=Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set;
 setter.call(e,text);
 e.dispatchEvent(new Event('input',{{bubbles:true}}));
 e.dispatchEvent(new Event('change',{{bubbles:true}}));
}}else{{
 const fillRich={fill_rich};
 if(!fillRich(e,text))return 'failed';
}}
const current=read(e);
const norm=s=>s.replace(/\r\n?/g,'\n').replace(/\n{{3,}}/g,'\n\n');
if(current===text||(e.tagName!=='TEXTAREA'&&norm(current)===norm(text))){{
 // Without WeakRef, leave the text unowned: never retain an editor or
 // replace an occupied field if its identity cannot be verified.
 if(typeof WeakRef==='function'){{
  const marker={{
   element:new WeakRef(e),prompt:text,actual:current,url:location.href,valid:true,
   events:['input','change','keydown','paste','drop','compositionstart'],
   handleEvent(ev){{
    if(ev.type!=='keydown'||(ev.key==='Enter'&&!ev.shiftKey))this.revoke();
   }},
   revoke(){{
    this.valid=false;
    if(window.__pocketDraft===this)delete window.__pocketDraft;
    const editor=this.element.deref();
    if(editor)for(const type of this.events)editor.removeEventListener(type,this,true);
   }}
  }};
  window.__pocketDraft=marker;
  for(const type of marker.events)e.addEventListener(type,marker,{{capture:true}});
 }}
 return 'filled';
}}
return 'failed';
}})()"#
    )
}

/// Direct action-bar click (without external selection): inserts or swaps a leading
/// prompt instruction while preserving 100% of any existing user text and never auto-sending.
/// Returns one of: "filled" | "no-editor" | "ambiguous" | "wrong-host" | "failed".
pub fn apply_action_prefix_script(
    client: &ClientDef,
    instruction: &str,
    previous_prefix: Option<&str>,
) -> String {
    let origin = json_str(client.origin);
    let inst_json = json_str(instruction);
    let prev_json = json_opt(previous_prefix);
    let editors = editors_js(client, true);
    format!(
        r#"(()=>{{
if(location.origin!=={origin}||window.top!==window)return 'wrong-host';
const inst={inst_json},prevInst={prev_json};
const editors={editors};
if(!editors.length)return 'no-editor';
if(editors.length!==1)return 'ambiguous';
const read={READ_TEXT_JS};
const e=editors[0];
if(({NON_TEXT_ATTACHMENT_JS})(e))return 'draft';
const old=read(e);
const prefix=inst+'\n\n';
let body=old;
const marker=window.__pocketPrefix;
if(marker&&prevInst&&marker.element?.deref?.()===e&&marker.url===location.href&&marker.prefix===prevInst+'\n\n'){{
 const oldPre=marker.prefix;
 if(old.startsWith(oldPre))body=old.slice(oldPre.length);
 else if(old.startsWith(prevInst))body=old.slice(prevInst.length).replace(/^\r?\n+/,'');
}}
const nextText=body.length?(prefix+body):prefix;
e.focus({{preventScroll:true}});
if(e.tagName==='TEXTAREA'){{
 const setter=Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set;
 setter.call(e,nextText);
 e.selectionStart=e.selectionEnd=nextText.length;
 e.dispatchEvent(new Event('input',{{bubbles:true}}));
 e.dispatchEvent(new Event('change',{{bubbles:true}}));
}}else{{
 const range=document.createRange();
 range.selectNodeContents(e);
 const sel=getSelection();
 sel.removeAllRanges();
 sel.addRange(range);
 if(!document.execCommand('insertText',false,nextText))return 'failed';
 e.dispatchEvent(new Event('input',{{bubbles:true}}));
}}
window.__pocketPrefix=typeof WeakRef==='function'?{{element:new WeakRef(e),prefix,url:location.href}}:null;
return 'filled';
}})()"#
    )
}

const FILL_RICH_EDITOR_JS: &str = r#"(e,text)=>{
const read={READ_TEXT_JS};
const needle=text.trim().slice(0,12);
const matches=()=>!needle||read(e).trim().includes(needle);
const selectAll=()=>{
 const range=document.createRange();
 range.selectNodeContents(e);
 const sel=getSelection();
 if(sel){sel.removeAllRanges();sel.addRange(range);}
};
e.focus({preventScroll:true});
if(typeof e.matches==='function'&&e.matches('[data-slate-editor=true]')){
 selectAll();
 try{
  const dt=new DataTransfer();
  dt.setData('text/plain',text);
  e.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,cancelable:true,clipboardData:dt}));
 }catch(_){}
 if(matches())return true;
 try{
  const leaf=e.querySelector('[data-slate-string="true"],[data-slate-zero-width]');
  if(leaf){
   const r=document.createRange();
   r.selectNodeContents(leaf);
   r.collapse(false);
   const sel=getSelection();
   if(sel){sel.removeAllRanges();sel.addRange(r);}
  }
  const dt=new DataTransfer();
  dt.setData('text/plain',text);
  e.dispatchEvent(new InputEvent('beforeinput',{inputType:'insertFromPaste',data:text,dataTransfer:dt,bubbles:true,cancelable:true}));
 }catch(_){}
 if(matches())return true;
 selectAll();
 if(document.execCommand('insertText',false,text)){
  e.dispatchEvent(new Event('input',{bubbles:true}));
  return true;
 }
 return false;
}
selectAll();
try{
 const dt=new DataTransfer();
 dt.setData('text/plain',text);
 e.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,cancelable:true,clipboardData:dt}));
 if(matches())return true;
}catch(_){}
selectAll();
if(!document.execCommand('insertText',false,text))return false;
e.dispatchEvent(new Event('input',{bubbles:true}));
return true;
}"#;

const WEB_EXTRACT_ANSWERS_JS: &str = r#"()=>{
const sel='.ds-markdown,[data-testid="message_text_content"],[data-message-author-role="assistant"],.flow-markdown-body,[class*="markdown" i],[class*="message-content" i]';
const thinkSel='.ds-think-content,[class*="think" i],[class*="reason" i],[class*="thought" i]';
const userSel='[data-testid="send_message"],[data-message-author-role="user"],[class*="user-message" i],[class*="send-message" i]';
// All visibility information is scoped to one poll, including ancestors.
// A background WebView can lack layout boxes for perfectly valid text.
const hidden='[hidden],[aria-hidden="true" i]';
const omit='button,style,script,svg,.citation,.citation-ref,.citation-marker,[data-citation-id],[role="button" i],'+hidden+','+thinkSel+','+userSel+',[class*="search-view" i]';
const visibility=new WeakMap();
const nonWs=/\S/;
function included(el){
 if(el.hidden||el.matches(omit))return false;
 const css=getComputedStyle(el);
 return css.display!=='none'&&css.visibility!=='hidden';
}
function visible(el){
 // Share ancestor and exclusion checks across candidate roots.
 // Walk back down from the first known ancestor so an omitted branch
 // (e.g. a user message) needs no style reads for any of its descendants.
 const chain=[];
 let ok=true;
 for(let cur=el;cur;cur=cur.parentElement){
  const known=visibility.get(cur);
  if(known!==undefined){ok=known;break;}
  chain.push(cur);
 }
 for(let i=chain.length-1;i>=0;i--){
  const cur=chain[i];
  if(ok)ok=included(cur);
  visibility.set(cur,ok);
 }
 return ok;
}
function hasText(root){
 if(!root.firstElementChild)return nonWs.test(root.textContent);
 let node=root.firstChild;
 while(node){
  if(node.nodeType===3){
   if(nonWs.test(node.data))return true;
  }else if(node.nodeType===1&&included(node)){
   if(node.firstChild){node=node.firstChild;continue;}
  }
  while(node!==root&&!node.nextSibling){
   node=node.parentNode;
   if(node===root)return false;
  }
  node=node.nextSibling;
 }
 return false;
}
const block=/^(DIV|P|PRE|LI|UL|OL|H[1-6]|SECTION|ARTICLE|BLOCKQUOTE|TABLE|TR|DL|DT|DD|FIGURE|FIGCAPTION)$/;
function extract(root){
 if(!root.firstElementChild)return root.textContent.trim();
 let out='',sep='';
 const newline=()=>{if(out)sep='\n';};
 // Descend only through included nodes. Ancestors need no recheck here.
 let node=root.firstChild;
 while(node){
  if(node.nodeType===3){
   const text=node.data;
   if(text && (!sep||text.trim())){
    out+=sep+text;
    sep='';
   }
  }else if(node.nodeType===1&&included(node)){
   if(node.tagName==='BR'){out+='\n';sep='';}
   else if(block.test(node.tagName)&&sep!=='\t')newline();
   if(node.firstChild){node=node.firstChild;continue;}
  }
  while(node!==root&&!node.nextSibling){
   node=node.parentNode;
   if(node===root)return out.trim();
   if(block.test(node.tagName))newline();
   else if(node.tagName==='TD'||node.tagName==='TH')sep='\t';
  }
  node=node.nextSibling;
 }
 return out.trim();
}
// Only a previously accepted outermost root can swallow a later candidate.
// A conversation wrapper spanning user and assistant messages is not an answer.
let root=null,count=0,lastRoot=null;
for(const n of document.querySelectorAll(sel)){
 if(root&&root.contains(n))continue;
 if(!visible(n))continue;
 if(n.querySelector(userSel)&&n.querySelector(sel))continue;
 root=n;
 if(hasText(n)){count++;lastRoot=n;}
}
return {count,last:lastRoot?extract(lastRoot):''};
}"#;

const WEB_CHALLENGE_CHECK_JS: &str = r#"()=>{
const href=location.href.toLowerCase();
if(href.includes('/login')||href.includes('/signin')||href.includes('/sign_in')||href.includes('/auth'))return true;
const isVis=el=>{const r=el.getBoundingClientRect();if(r.width<=2||r.height<=2)return false;const st=getComputedStyle(el);return st.display!=='none'&&st.visibility!=='hidden'&&st.opacity!=='0';};
const capSel='iframe[src*="captcha"],iframe[src*="turnstile"],iframe[src*="geetest"],[class*="captcha" i],[id*="captcha" i],[class*="verify-slider" i]';
if(Array.from(document.querySelectorAll(capSel)).some(isVis))return true;
return false;
}"#;

const WEB_LOGIN_DIALOG_CHECK_JS: &str = r#"()=>{
const isVis=el=>{const r=el.getBoundingClientRect();if(r.width<160||r.height<120)return false;const st=getComputedStyle(el);return st.display!=='none'&&st.visibility!=='hidden'&&st.opacity!=='0';};
const dialogs=Array.from(document.querySelectorAll('[role="dialog"],[class*="login-modal" i],[class*="loginModal" i],[class*="auth-modal" i],[class*="passport" i]')).filter(isVis);
for(const d of dialogs){
 const txt=(d.innerText||'').toLowerCase();
 if(txt.includes('扫码登录')||txt.includes('手机号登录')||txt.includes('验证码登录')||txt.includes('微信登录')||txt.includes('请先登录')||txt.includes('sign in')||txt.includes('log in')){
  return true;
 }
}
return false;
}"#;

/// STRICTLY for the isolated `bridge-predict-*` worker window (NEVER called on `site-*` or `sidecar-*`).
/// Step 1 of two-step React-safe submission: verifies origin & login/CAPTCHA walls (never bypasses them),
/// records existing assistant answers, and fills the composer so React can re-render and enable Send.
pub fn web_query_fill_script(client: &ClientDef, prompt: &str) -> String {
    let origin = json_str(client.origin);
    let text_json = json_str(prompt);
    let editors = editors_js(client, true);
    let fill_rich = FILL_RICH_EDITOR_JS.replace("{READ_TEXT_JS}", READ_TEXT_JS);
    format!(
        r#"(()=>{{
if(location.origin!=={origin}||window.top!==window)return JSON.stringify({{status:'wrong-host'}});
if(({WEB_CHALLENGE_CHECK_JS})()||({WEB_LOGIN_DIALOG_CHECK_JS})())return JSON.stringify({{status:'needs-auth'}});
const editors={editors};
if(!editors.length){{
 const bodyText=(document.body?.innerText||'').slice(0,1200).toLowerCase();
 const authWall=bodyText.includes('扫码登录')||bodyText.includes('手机号登录')||bodyText.includes('请先登录')||bodyText.includes('sign in')||bodyText.includes('log in');
 return JSON.stringify({{status:authWall?'needs-auth':'no-editor'}});
}}
const e=editors[0];
const answers=({WEB_EXTRACT_ANSWERS_JS})();
const before=answers.count;
const before_text=answers.last;
const text={text_json};
e.focus({{preventScroll:true}});
if(e.tagName==='TEXTAREA'){{
 const setter=Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set;
 setter.call(e,text);
 e.dispatchEvent(new Event('input',{{bubbles:true}}));
 e.dispatchEvent(new Event('change',{{bubbles:true}}));
}}else{{
 const fillRich={fill_rich};
 if(!fillRich(e,text))return JSON.stringify({{status:'failed'}});
}}
return JSON.stringify({{status:'filled',before,before_text}});
}})()"#
    )
}

/// STRICTLY for the isolated `bridge-predict-*` worker window.
/// Step 2 of two-step React-safe submission (invoked after a ~180ms pause so React enables Send):
/// locates the explicit send button (DeepSeek/Doubao/Qianwen/Kimi) or rightmost icon-only enabled
/// button inside the composer container (excluding voice/mic/attachment icons), with Enter fallback.
pub fn web_query_submit_script(client: &ClientDef) -> String {
    let origin = json_str(client.origin);
    let editors = editors_js(client, true);
    format!(
        r#"(()=>{{
if(location.origin!=={origin}||window.top!==window)return JSON.stringify({{status:'wrong-host'}});
if(({WEB_CHALLENGE_CHECK_JS})()||({WEB_LOGIN_DIALOG_CHECK_JS})())return JSON.stringify({{status:'needs-auth'}});
const editors={editors};
if(!editors.length)return JSON.stringify({{status:'no-editor'}});
const e=editors[0];
const isVisible=el=>{{const r=el.getBoundingClientRect();if(r.width<=10||r.height<=10)return false;const st=getComputedStyle(el);return st.display!=='none'&&st.visibility!=='hidden'&&st.opacity!=='0'&&st.pointerEvents!=='none';}};
const isEnabled=el=>!el.disabled&&el.getAttribute('aria-disabled')!=='true'&&!el.classList.contains('disabled');
const explicitSel='button#flow-end-msg-send,button[data-testid="chat_input_send_button"],button[data-testid*="send" i],button[aria-label*="发送" i],button[aria-label*="send" i],.send-button-container:not(.disabled)';
const explicit=Array.from(document.querySelectorAll(explicitSel)).find(b=>isVisible(b)&&isEnabled(b));
if(explicit){{
 explicit.click();
 return JSON.stringify({{status:'sent',method:'explicit'}});
}}
const isNonSend=el=>{{
 const a=((el.getAttribute('aria-label')||'')+' '+(el.getAttribute('data-testid')||'')+' '+(el.className||'')).toLowerCase();
 return /mic|voice|audio|语音|麦克风|upload|attach|上传|附件|toolkit/.test(a);
}};
let box=e.parentElement,best=null;
for(let i=0;i<6&&box&&box!==document.body;i++,box=box.parentElement){{
 const br=box.getBoundingClientRect();
 if(br.height>380)break;
 const btns=Array.from(box.querySelectorAll('button,div[role="button"]')).filter(b=>{{
  if(!isVisible(b)||!isEnabled(b)||isNonSend(b))return false;
  if(!b.querySelector('svg'))return false;
  return (b.innerText||'').trim()==='';
 }});
 if(btns.length){{
  btns.sort((a,b)=>a.getBoundingClientRect().right-b.getBoundingClientRect().right);
  best=btns[btns.length-1];
 }}
}}
if(best){{
 best.click();
 return JSON.stringify({{status:'sent',method:'icon-rightmost'}});
}}
e.focus({{preventScroll:true}});
e.dispatchEvent(new KeyboardEvent('keydown',{{key:'Enter',code:'Enter',keyCode:13,which:13,bubbles:true,cancelable:true}}));
return JSON.stringify({{status:'sent',method:'enter'}});
}})()"#
    )
}

/// STRICTLY for the isolated `bridge-predict-*` worker window.
/// Polls assistant response text (excluding user bubbles & reasoning/think blocks), checks streaming
/// indicators, and detects visible login dialogs / CAPTCHA walls promptly without ever bypassing them.
pub fn web_query_poll_script(client: &ClientDef, before_count: usize, before_text: &str) -> String {
    let origin = json_str(client.origin);
    let before_text_json = json_str(before_text);
    let editors = editors_js(client, true);
    format!(
        r#"(()=>{{
if(location.origin!=={origin}||window.top!==window)return JSON.stringify({{status:'wrong-host'}});
if(({WEB_CHALLENGE_CHECK_JS})()||({WEB_LOGIN_DIALOG_CHECK_JS})())return JSON.stringify({{status:'needs-auth'}});
const beforeCount={before_count};
const beforeText={before_text_json};
const stopBtn=document.querySelector('button[aria-label*="停止" i],button[aria-label*="stop" i],[data-testid*="stop" i]');
let streaming=!!(stopBtn&&stopBtn.offsetParent!==null);
if(!streaming){{
 const editors={editors};
 const e=editors[0];
 if(e){{
  let box=e.parentElement;
  for(let i=0;i<6&&box&&box!==document.body;i++,box=box.parentElement){{
   const br=box.getBoundingClientRect();
   if(br.height>380)break;
   const btns=Array.from(box.querySelectorAll('button,div[role="button"]')).filter(b=>{{
    const r=b.getBoundingClientRect();
    return r.width>10&&r.height>10&&!!b.querySelector('svg')&&(b.innerText||'').trim()==='';
   }});
   if(btns.length){{
    btns.sort((a,b)=>a.getBoundingClientRect().right-b.getBoundingClientRect().right);
    const rightmost=btns[btns.length-1];
    if(rightmost.querySelector('svg rect')&&!rightmost.querySelector('svg path[d*="M"]')){{
     streaming=true;
    }}
   }}
  }}
 }}
}}
const answers=({WEB_EXTRACT_ANSWERS_JS})();
const hasNew=answers.count>beforeCount||(answers.count>0&&answers.last!==beforeText);
const latest=hasNew&&answers.count?answers.last:'';
if(!latest)return JSON.stringify({{status:'pending',text:'',streaming,count:answers.count}});
if(streaming)return JSON.stringify({{status:'pending',text:latest,streaming:true,count:answers.count}});
return JSON.stringify({{status:'done',text:latest,streaming:false,count:answers.count}});
}})()"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_query_scripts_check_origin_auth_and_cover_all_four_clients() {
        let fill = web_query_fill_script(&ALL[1], "predict 3 prompts");
        assert!(fill.contains("https://www.doubao.com"));
        assert!(fill.contains("tiptap.ProseMirror"));
        assert!(fill.contains("needs-auth"));
        assert!(fill.contains("data-testid=\"send_message\""));

        let submit = web_query_submit_script(&ALL[3]);
        assert!(submit.contains(".send-button-container:not(.disabled)"));
        assert!(submit.contains("flow-end-msg-send"));
        assert!(submit.contains("mic|voice"));
        assert!(!submit.contains(r#"div[role="button"][aria-disabled="false"]"#));

        let poll = web_query_poll_script(&ALL[0], 0, "");
        assert!(poll.contains("needs-auth"));
        assert!(poll.contains("streaming"));
        assert!(poll.contains(".ds-think-content"));
        assert!(poll.contains("扫码登录"));
    }

    #[test]
    fn resolves_all_four_clients_and_defaults_to_deepseek() {
        assert_eq!(find("deepseek").unwrap().origin, "https://chat.deepseek.com");
        assert_eq!(find("doubao").unwrap().origin, "https://www.doubao.com");
        assert!(find("qianwen").unwrap().rich_editor);
        assert!(find("kimi").unwrap().rich_editor);
        assert_eq!(find_or_default("unknown").id, "deepseek");
    }

    #[test]
    fn insert_script_checks_origin_and_never_triggers_send() {
        let script = insert_prompt_script(&ALL[0], "hello\u{2028}world", None, true);
        assert!(script.contains("https://chat.deepseek.com"));
        assert!(script.contains("\\u2028"));
        assert!(script.contains("replaceAny=true"));
        assert!(!script.contains(".submit("));
        assert!(!script.contains("button[type=submit]"));
    }

    #[test]
    fn focus_script_skips_occupied_fields() {
        let script = focus_composer_script(&ALL[2]);
        assert!(script.contains("data-slate-editor=true"));
        assert!(script.contains("occupied"));
    }

    #[test]
    fn prefix_action_script_preserves_body_and_never_sends() {
        let script = apply_action_prefix_script(&ALL[0], "请翻译以下内容：", Some("请润色："));
        assert!(script.contains("https://chat.deepseek.com"));
        assert!(script.contains("window.__pocketPrefix"));
        assert!(!script.contains(".submit("));
        assert!(!script.contains("button[type=submit]"));
    }
}
