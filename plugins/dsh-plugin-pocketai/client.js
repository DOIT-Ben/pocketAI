// Real DeepSeek Harness (DSH 0.4.x / 0.2.x) Web Client bundle for dsh-plugin-pocketai.
// Zero external @deepseek-ai runtime imports (bundle purity gate compliant).
// Uses window.__ModuleLoader__.load({ id: 'dsh-plugin-pocketai', factory }) matching
// DSH client-modules loader requirements.
window.__ModuleLoader__.load({
  id: 'dsh-plugin-pocketai',
  factory: function () {
    'use strict';
    var module = { exports: {} };
    var exports = module.exports;

    var API_BASE = '/api/pocketai-bridge';
    var CLIENTS = [
      { id: 'deepseek', name: 'DeepSeek' },
      { id: 'doubao', name: '豆包' },
      { id: 'qianwen', name: '千问' },
      { id: 'kimi', name: 'Kimi' },
    ];
    var ACTION_LABELS = {
      explain: '解释',
      translate: '翻译',
      polish: '润色',
      summarize: '总结',
      question: '随手问',
    };

    function truncate(text, max) {
      var s = String(text || '').replace(/\s+\n/g, '\n').trim();
      return s.length <= max ? s : s.slice(0, max - 1) + '…';
    }

    function stripThinkTags(text) {
      var s = String(text || '');
      s = s.replace(/<think>[\s\S]*?<\/think>/gi, '');
      s = s.replace(/<think>[\s\S]*$/gi, '');
      return s.replace(/\r\n?/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
    }

    function copyText(text) {
      var s = String(text || '');
      if (!s) return Promise.resolve(false);
      var fallback = function () {
        try {
          var ta = document.createElement('textarea');
          ta.value = s;
          ta.setAttribute('readonly', '');
          ta.style.cssText = 'position:fixed;left:-9999px;top:-9999px;opacity:0;';
          (document.body || document.documentElement).appendChild(ta);
          ta.focus();
          ta.select();
          var ok = document.execCommand('copy');
          ta.remove();
          return ok;
        } catch (_) {
          return false;
        }
      };
      if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
        return navigator.clipboard.writeText(s).then(function () {
          return true;
        }).catch(function () {
          return fallback();
        });
      }
      return Promise.resolve(fallback());
    }

    function apiFetch(path, method, body, externalSignal, timeoutMs) {
      var headers = { 'x-pocketai-dsh': '1' };
      if (body !== undefined) headers['content-type'] = 'application/json';
      var ctrl = typeof AbortController === 'function' ? new AbortController() : null;
      var timedOut = false;
      var timer = null;
      var onExtAbort = function () {
        if (ctrl) ctrl.abort();
      };
      if (externalSignal) {
        if (externalSignal.aborted) {
          return Promise.resolve({ ok: false, aborted: true });
        }
        externalSignal.addEventListener('abort', onExtAbort, { once: true });
      }
      if (ctrl && timeoutMs !== 0) {
        timer = setTimeout(function () {
          timedOut = true;
          ctrl.abort();
        }, timeoutMs || 30000);
      }
      return fetch(API_BASE + path, {
        method: method || 'GET',
        credentials: 'same-origin',
        headers: headers,
        body: body !== undefined ? JSON.stringify(body) : undefined,
        signal: ctrl ? ctrl.signal : undefined,
      }).then(function (res) {
        if (timer) clearTimeout(timer);
        if (externalSignal) externalSignal.removeEventListener('abort', onExtAbort);
        return res.json().catch(function () {
          return { ok: false, error: 'http_' + res.status };
        });
      }).catch(function (err) {
        if (timer) clearTimeout(timer);
        if (externalSignal) externalSignal.removeEventListener('abort', onExtAbort);
        if (externalSignal && externalSignal.aborted) {
          return { ok: false, aborted: true };
        }
        if (timedOut) {
          return { ok: false, error: '请求超时，请重试' };
        }
        return { ok: false, error: String((err && err.message) || err || 'network_error') };
      });
    }

    function safeCtxGet(ctx, name) {
      try {
        if (ctx && typeof ctx.get === 'function') return ctx.get(name);
      } catch (_) {}
      return null;
    }

    function getActiveMainSessionId(ctx) {
      try {
        var sessions = safeCtxGet(ctx, 'sessions');
        if (sessions && sessions.list && typeof sessions.list.getSnapshot === 'function') {
          var snap = sessions.list.getSnapshot();
          if (snap && snap.byId) {
            var ids = Object.keys(snap.byId);
            for (var i = 0; i < ids.length; i++) {
              var row = snap.byId[ids[i]];
              if (row && row.retainedBy && row.retainedBy.mainView > 0) {
                return row.id || ids[i];
              }
            }
          }
        }
      } catch (_) {}
      var node = document.querySelector('[data-conversation-session]');
      return node ? (node.getAttribute('data-conversation-session') || '') : '';
    }

    function detectDarkTheme() {
      try {
        var root = document.documentElement;
        var body = document.body;
        var dt =
          (root && root.getAttribute('data-theme')) ||
          (body && body.getAttribute('data-theme')) ||
          '';
        if (dt === 'dark') return true;
        if (dt === 'light') return false;
        if (root && root.classList && root.classList.contains('dark')) return true;
        if (body && body.classList && body.classList.contains('dark')) return true;
        var target = body || root;
        if (target && typeof getComputedStyle === 'function') {
          var bg = getComputedStyle(target).backgroundColor || '';
          var m = bg.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)/);
          if (m) {
            var alpha = m[4] === undefined ? 1 : parseFloat(m[4]);
            if (alpha > 0.2) {
              var lum = 0.299 * Number(m[1]) + 0.587 * Number(m[2]) + 0.114 * Number(m[3]);
              return lum < 140;
            }
          }
        }
        return !!(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
      } catch (_) {
        return false;
      }
    }

    // Reads real DSH 0.4.x ([data-chat-flow] / [data-chat-flow-kind]) first,
    // then gracefully falls back to DSH 0.2.x ([data-time-hover-root]) and generic chat markup.
    function collectDshTurns() {
      var turns = [];
      var flowNodes = document.querySelectorAll('[data-chat-flow] [data-chat-flow-kind]');
      if (flowNodes.length > 0) {
        for (var i = 0; i < flowNodes.length; i++) {
          var el = flowNodes[i];
          var kind = el.getAttribute('data-chat-flow-kind') || '';
          if (kind === 'user' || kind === 'steering') {
            var bubble = el.querySelector('[class*="bubble"]');
            var uText = '';
            if (bubble) {
              uText = (bubble.innerText || bubble.textContent || '').trim();
            } else {
              var uClone = el.cloneNode(true);
              uClone.querySelectorAll('time, button, [class*="actions"]').forEach(function (n) { n.remove(); });
              uText = (uClone.innerText || uClone.textContent || '').trim();
            }
            uText = stripThinkTags(uText);
            if (uText.length >= 1) {
              turns.push({ role: 'user', content: truncate(uText, 900) });
            }
          } else if (kind === 'assistant-step') {
            if (
              el.getAttribute('data-chat-group-part') === 'reasoning' ||
              el.hasAttribute('data-turn-process-hidden') ||
              el.hasAttribute('hidden')
            ) {
              continue;
            }
            var aClone = el.cloneNode(true);
            aClone
              .querySelectorAll('[data-turn-process-inline], [class*="reasoning" i], [class*="think" i], button, time, [class*="actions"]')
              .forEach(function (n) { n.remove(); });
            var aText = stripThinkTags(aClone.innerText || aClone.textContent || '');
            if (aText.length >= 2) {
              if (turns.length > 0 && turns[turns.length - 1].role === 'assistant') {
                turns[turns.length - 1].content = truncate(turns[turns.length - 1].content + '\n' + aText, 900);
              } else {
                turns.push({ role: 'assistant', content: truncate(aText, 900) });
              }
            }
          }
        }
        return turns.slice(-6);
      }

      // Legacy DSH 0.2.x & standalone test fallback
      var seen = new Set();
      var timeRows = document.querySelectorAll('[data-time-hover-root]');
      for (var tIdx = 0; tIdx < timeRows.length; tIdx++) {
        var row = timeRows[tIdx];
        var txt = stripThinkTags(row.innerText || row.textContent || '');
        if (txt.length < 2) continue;
        var isUser = !!row.querySelector('[class*="bubble"]');
        var key = (isUser ? 'u:' : 'a:') + txt.slice(0, 60);
        if (seen.has(key)) continue;
        seen.add(key);
        turns.push({ role: isUser ? 'user' : 'assistant', content: truncate(txt, 900) });
      }
      if (turns.length === 0) {
        var generic = document.querySelectorAll(
          '[data-focus-flow] [class*="assistant"], [data-message-author-role], [data-role="user"], [data-role="assistant"], article'
        );
        for (var j = 0; j < generic.length; j++) {
          var g = generic[j];
          var gt = stripThinkTags(g.innerText || g.textContent || '');
          if (gt.length < 2) continue;
          var rawRole =
            g.getAttribute('data-message-author-role') ||
            g.getAttribute('data-role') ||
            ((g.className || '').toString().toLowerCase().indexOf('user') !== -1 ? 'user' : 'assistant');
          turns.push({
            role: rawRole.toLowerCase().indexOf('user') !== -1 ? 'user' : 'assistant',
            content: truncate(gt, 900),
          });
        }
      }
      return turns.slice(-6);
    }

    function isDshStreaming(ctx) {
      try {
        var sessions = safeCtxGet(ctx, 'sessions');
        var sid = getActiveMainSessionId(ctx);
        if (sessions && sid && typeof sessions.binding === 'function') {
          var b = sessions.binding(sid);
          if (b && b.session && typeof b.session.getSnapshot === 'function') {
            var snap = b.session.getSnapshot();
            if (snap && snap.running) return true;
          }
        }
      } catch (_) {}
      return !!document.querySelector('[data-chat-running], [data-streaming="true"], [data-streaming=""]');
    }

    function findDshComposer() {
      var direct = document.querySelector('[data-composer-input][contenteditable="true"]');
      if (direct) {
        var dr = direct.getBoundingClientRect();
        if (dr.width > 100 && dr.height >= 16) return direct;
      }
      var list = document.querySelectorAll(
        'textarea:not([disabled]):not([readonly]), [contenteditable="true"][role="textbox"]'
      );
      var best = null;
      for (var i = 0; i < list.length; i++) {
        var el = list[i];
        var r = el.getBoundingClientRect();
        if (r.width > 120 && r.height >= 16) best = el;
      }
      return best;
    }

    function fillDshComposer(ctx, text) {
      var clean = String(text || '');
      // 1. Primary path: DSH native Cordis conversation.input.for(binding.ctx).setDraft()
      try {
        var sessions = safeCtxGet(ctx, 'sessions');
        var conversation = safeCtxGet(ctx, 'conversation');
        var sid = getActiveMainSessionId(ctx);
        if (
          sessions &&
          conversation &&
          conversation.input &&
          sid &&
          typeof sessions.binding === 'function' &&
          typeof conversation.input.for === 'function'
        ) {
          var binding = sessions.binding(sid);
          if (binding && binding.ctx) {
            var input = conversation.input.for(binding.ctx);
            if (input && typeof input.setDraft === 'function') {
              input.setDraft(clean);
              if (typeof input.focus === 'function') input.focus();
              return true;
            }
          }
        }
      } catch (_) {}

      // 2. Fallback: Lexical [data-composer-input] via synthetic ClipboardEvent('paste')
      var el = findDshComposer();
      if (!el) return false;
      el.focus({ preventScroll: true });

      if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
        var desc = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value');
        if (desc && desc.set) desc.set.call(el, clean);
        else el.value = clean;
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
        return true;
      }

      try {
        var sel = window.getSelection();
        var range = document.createRange();
        range.selectNodeContents(el);
        if (sel) {
          sel.removeAllRanges();
          sel.addRange(range);
        }
      } catch (_) {}

      // DSH keymap.ts intercepts PASTE_COMMAND -> handlers.pasteText(text)
      try {
        if (typeof DataTransfer === 'function' && typeof ClipboardEvent === 'function') {
          var dt = new DataTransfer();
          dt.setData('text/plain', clean);
          var pasteEvt = new ClipboardEvent('paste', {
            bubbles: true,
            cancelable: true,
            clipboardData: dt,
          });
          el.dispatchEvent(pasteEvt);
          var nowTxt = (el.innerText || el.textContent || '').trim();
          if (clean.length === 0 || nowTxt.indexOf(clean.slice(0, Math.min(10, clean.length))) !== -1) {
            return true;
          }
        }
      } catch (_) {}

      try {
        document.execCommand('insertText', false, clean);
        el.dispatchEvent(new Event('input', { bubbles: true }));
        return true;
      } catch (_) {
        return false;
      }
    }

    // Safe minimal markdown -> DOM renderer (no innerHTML with untrusted content)
    function renderSafeMarkdown(container, rawText) {
      container.replaceChildren();
      var text = String(rawText || '').replace(/\r\n?/g, '\n').trim();
      if (!text) return;

      var blocks = text.split(/```/);
      for (var b = 0; b < blocks.length; b++) {
        var part = blocks[b];
        if (b % 2 === 1) {
          var firstNl = part.indexOf('\n');
          var codeBody = firstNl !== -1 ? part.slice(firstNl + 1) : part;
          var pre = document.createElement('pre');
          pre.className = 'md-pre';
          var code = document.createElement('code');
          code.textContent = codeBody.replace(/\n$/, '');
          pre.appendChild(code);
          container.appendChild(pre);
          continue;
        }
        var lines = part.split('\n');
        var listEl = null;
        for (var i = 0; i < lines.length; i++) {
          var line = lines[i].trim();
          if (!line) {
            listEl = null;
            continue;
          }
          var bullet = line.match(/^([-*•]|\d+[.)、])\s+(.*)$/);
          if (bullet) {
            if (!listEl) {
              listEl = document.createElement('ul');
              listEl.className = 'md-ul';
              container.appendChild(listEl);
            }
            var li = document.createElement('li');
            appendInlineTokens(li, bullet[2]);
            listEl.appendChild(li);
          } else {
            listEl = null;
            var p = document.createElement('p');
            p.className = 'md-p';
            var heading = line.match(/^#{1,4}\s+(.*)$/);
            if (heading) {
              p.className = 'md-h';
              appendInlineTokens(p, heading[1]);
            } else {
              appendInlineTokens(p, line);
            }
            container.appendChild(p);
          }
        }
      }
    }

    function appendInlineTokens(parent, line) {
      var re = /(`[^`]+`|\*\*[^*]+\*\*)/g;
      var last = 0;
      var m;
      while ((m = re.exec(line)) !== null) {
        if (m.index > last) {
          parent.appendChild(document.createTextNode(line.slice(last, m.index)));
        }
        var tok = m[0];
        if (tok.charAt(0) === '`') {
          var c = document.createElement('code');
          c.className = 'md-code';
          c.textContent = tok.slice(1, -1);
          parent.appendChild(c);
        } else {
          var strong = document.createElement('strong');
          strong.textContent = tok.slice(2, -2);
          parent.appendChild(strong);
        }
        last = re.lastIndex;
      }
      if (last < line.length) {
        parent.appendChild(document.createTextNode(line.slice(last)));
      }
    }

    function mountOverlay(ctx) {
      if (typeof document === 'undefined' || !document.documentElement) return function () {};

      var includeCtx = true;
      var autoPredict = true;
      var clientIdx = 0;
      var selectedText = '';
      var selectedContext = '';
      var lastSelRect = null;
      var lastAssistantHash = '';
      var lastSessionId = getActiveMainSessionId(ctx);
      var wasStreaming = false;
      var predictBusy = false;
      var predictReqId = 0;
      var predictAbort = null;
      var lastSuggestions = [];
      var lastPredictMeta = null;
      var activeSuggIdx = 0;
      var bridgeConnected = false;
      var bridgePort = 0;
      var answerReqId = 0;
      var answerAbort = null;
      var lastAnswerCtx = null;
      var qaTurns = [];
      var lastConversationUrl = '';
      var modelMenuOnPick = null;
      var toastTimer = null;
      var settleTimer = null;
      var barInputMode = false;

      var host = document.createElement('div');
      host.setAttribute('data-pocketai-dsh', '1');
      host.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483640;';
      var shadow = host.attachShadow({ mode: 'open' });

      var style = document.createElement('style');
      style.textContent = [
        '* { box-sizing:border-box; font-family:"Segoe UI Variable Text","Segoe UI","Microsoft YaHei UI",system-ui,sans-serif; }',
        '.root { --bg:rgba(255,255,255,0.97); --bg-soft:rgba(248,248,250,0.95); --fg:#18181b; --fg-muted:#52525b; --fg-dim:#71717a; --line:rgba(0,0,0,0.09); --line-strong:rgba(0,0,0,0.14); --hover:rgba(0,0,0,0.048); --active:rgba(0,0,0,0.082); --shadow:0 8px 28px rgba(0,0,0,0.09),0 1px 3px rgba(0,0,0,0.05); --code-bg:rgba(0,0,0,0.045); --ok:#22c55e; }',
        '.root.dark { --bg:rgba(24,24,27,0.96); --bg-soft:rgba(32,32,36,0.96); --fg:#f4f4f5; --fg-muted:#a1a1aa; --fg-dim:#8b8b96; --line:rgba(255,255,255,0.11); --line-strong:rgba(255,255,255,0.18); --hover:rgba(255,255,255,0.07); --active:rgba(255,255,255,0.13); --shadow:0 10px 32px rgba(0,0,0,0.48),0 1px 4px rgba(0,0,0,0.3); --code-bg:rgba(255,255,255,0.08); --ok:#34d399; }',

        /* Selection floating pill bar */
        '.bar { position:fixed; display:none; align-items:center; gap:3px; padding:4px 5px; border-radius:999px; background:var(--bg); color:var(--fg); border:1px solid var(--line); box-shadow:var(--shadow); backdrop-filter:blur(12px); pointer-events:auto; user-select:none; max-width:min(94vw,680px); }',
        '.bar.open { display:flex; }',
        '.ask-form { display:none; align-items:center; gap:4px; width:min(86vw,430px); }',
        '.bar.input-mode .bar-actions { display:none; }',
        '.bar.input-mode .ask-form { display:flex; }',
        '.bar-actions { display:flex; align-items:center; gap:3px; }',
        '.ask-input { flex:1; min-width:160px; height:26px; border:0; outline:none; background:transparent; color:var(--fg); font-size:12.5px; padding:0 8px; }',
        '.ask-input::placeholder { color:var(--fg-dim); }',

        /* In-place floating Answer Card */
        '.card { position:fixed; display:none; flex-direction:column; width:min(92vw,440px); border-radius:14px; background:var(--bg); color:var(--fg); border:1px solid var(--line); box-shadow:var(--shadow); backdrop-filter:blur(14px); pointer-events:auto; overflow:hidden; }',
        '.card.open { display:flex; }',
        '.card-head { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:8px 10px 7px 12px; border-bottom:1px solid var(--line); background:var(--bg-soft); }',
        '.card-title { display:flex; align-items:center; gap:6px; font-size:12px; color:var(--fg); min-width:0; }',
        '.card-ops { display:flex; align-items:center; gap:3px; flex-shrink:0; }',
        '.card-quote { padding:6px 12px; font-size:11.5px; color:var(--fg-dim); border-bottom:1px solid var(--line); white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }',
        '.card-body { padding:10px 12px; font-size:13px; line-height:1.58; color:var(--fg); max-height:290px; overflow-y:auto; user-select:text; }',
        '.card-turn-q { margin:10px 0 6px 0; padding:6px 9px; border-radius:9px; background:var(--hover); font-size:12px; color:var(--fg-muted); }',
        '.card-turn-a { margin:0 0 6px 0; }',
        '.followup-form { display:flex; align-items:center; gap:5px; padding:6px 10px; border-top:1px solid var(--line); background:var(--bg); }',
        '.followup-input { flex:1; min-width:120px; height:26px; border:1px solid var(--line); border-radius:999px; outline:none; background:var(--bg-soft); color:var(--fg); font-size:12px; padding:0 10px; }',
        '.followup-input:focus { border-color:var(--line-strong); }',
        '.followup-input::placeholder { color:var(--fg-dim); }',
        '.card-foot { display:flex; align-items:center; justify-content:space-between; gap:6px; padding:7px 10px; border-top:1px solid var(--line); background:var(--bg-soft); flex-wrap:wrap; }',
        '.card-foot-left, .card-foot-right { display:flex; align-items:center; gap:4px; }',

        /* Safe markdown inside Answer Card */
        '.md-p { margin:0 0 7px 0; } .md-p:last-child { margin-bottom:0; }',
        '.md-h { margin:2px 0 6px 0; font-weight:600; font-size:13px; }',
        '.md-ul { margin:0 0 7px 0; padding-left:18px; } .md-ul:last-child { margin-bottom:0; } .md-ul li { margin:2px 0; }',
        '.md-code { font-family:ui-monospace,Consolas,monospace; font-size:12px; padding:1px 5px; border-radius:5px; background:var(--code-bg); }',
        '.md-pre { margin:6px 0; padding:8px 10px; border-radius:8px; background:var(--code-bg); overflow-x:auto; font-family:ui-monospace,Consolas,monospace; font-size:12px; line-height:1.45; }',
        '.md-pre code { font-family:inherit; }',

        /* Zero-collision Prediction Shelf anchored above [data-composer-card] */
        '.shelf { position:fixed; display:none; flex-direction:column; gap:6px; padding:8px 10px; border-radius:14px; background:var(--bg); color:var(--fg); border:1px solid var(--line); box-shadow:var(--shadow); backdrop-filter:blur(12px); pointer-events:auto; user-select:none; }',
        '.shelf.open { display:flex; }',
        '.shelf-head { display:flex; align-items:center; justify-content:space-between; gap:8px; min-height:22px; }',
        '.shelf-left, .shelf-right { display:flex; align-items:center; gap:5px; }',
        '.shelf-label { font-size:11.5px; color:var(--fg-muted); letter-spacing:0.01em; }',
        '.shelf-list { display:flex; flex-direction:column; gap:4px; }',
        '.sugg-row { display:flex; align-items:center; gap:8px; width:100%; padding:6px 9px; border-radius:10px; border:1px solid var(--line); background:transparent; color:var(--fg); font-size:12.5px; line-height:1.42; text-align:left; cursor:pointer; transition:background 110ms ease,border-color 110ms ease; }',
        '.sugg-row:hover, .sugg-row.active { background:var(--hover); border-color:var(--line-strong); }',
        '.sugg-num { flex:none; width:17px; height:17px; border-radius:999px; background:var(--hover); color:var(--fg-dim); font-size:10.5px; display:inline-flex; align-items:center; justify-content:center; }',
        '.sugg-text { flex:1; min-width:0; word-break:break-word; }',
        '.sugg-kbd { flex:none; font-size:10.5px; line-height:1; padding:3px 6px; border-radius:5px; border:1px solid var(--line-strong); background:var(--bg-soft); color:var(--fg-muted); opacity:0; transition:opacity 110ms ease; }',
        '.sugg-row.active .sugg-kbd { opacity:1; }',
        '.sugg-sidecar { flex:none; height:22px; padding:0 6px; border:0; border-radius:6px; background:transparent; color:var(--fg-dim); font-size:11px; cursor:pointer; opacity:0; transition:opacity 110ms ease,background 110ms ease; }',
        '.sugg-row:hover .sugg-sidecar, .sugg-row.active .sugg-sidecar { opacity:1; }',
        '.sugg-sidecar:hover { background:var(--active); color:var(--fg); }',
        '.shelf-notice { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:4px 2px; font-size:12px; color:var(--fg-muted); }',
        '.shimmer { height:28px; border-radius:9px; background:linear-gradient(90deg,var(--hover) 25%,var(--active) 50%,var(--hover) 75%); background-size:200% 100%; animation:pk-shimmer 1.3s infinite linear; }',
        '@keyframes pk-shimmer { 0% { background-position:200% 0; } 100% { background-position:-200% 0; } }',

        /* Shared buttons & tags */
        '.btn { height:26px; padding:0 9px; border:0; border-radius:999px; background:transparent; color:var(--fg-muted); font-size:12px; font-weight:400; cursor:pointer; white-space:nowrap; display:inline-flex; align-items:center; gap:4px; transition:background 110ms ease,color 110ms ease; }',
        '.btn:hover { background:var(--hover); color:var(--fg); }',
        '.btn.primary { background:var(--active); color:var(--fg); }',
        '.btn.primary:hover { background:var(--line-strong); }',
        '.btn.sm { height:22px; padding:0 7px; font-size:11px; }',
        '.btn.toggle { border:1px solid var(--line); height:24px; padding:0 8px; font-size:11.5px; }',
        '.btn.toggle[aria-pressed="true"] { background:var(--active); border-color:transparent; color:var(--fg); }',
        '.tag { font-size:10.5px; color:var(--fg-dim); padding:1px 6px; border-radius:999px; border:1px solid var(--line); white-space:nowrap; }',
        '.sep { width:1px; height:14px; background:var(--line); margin:0 2px; flex:none; }',

        '.toast { position:fixed; right:16px; bottom:16px; padding:7px 12px; border-radius:999px; background:#18181b; color:#ffffff; font-size:12px; display:none; pointer-events:auto; box-shadow:0 6px 20px rgba(0,0,0,0.18); }',
        '.root.dark .toast { background:#f4f4f5; color:#18181b; }',
        '.toast.open { display:block; }',
        '.model-menu { position:fixed; display:none; flex-direction:column; gap:2px; min-width:112px; padding:4px; border-radius:11px; background:var(--bg); color:var(--fg); border:1px solid var(--line); box-shadow:var(--shadow); backdrop-filter:blur(12px); pointer-events:auto; user-select:none; z-index:20; }',
        '.model-menu.open { display:flex; }',
        '.model-opt { display:flex; align-items:center; justify-content:space-between; gap:10px; height:26px; padding:0 9px; border:0; border-radius:7px; background:transparent; color:var(--fg-muted); font-size:12px; cursor:pointer; text-align:left; }',
        '.model-opt:hover { background:var(--hover); color:var(--fg); }',
        '.model-opt.active { background:var(--active); color:var(--fg); }',
      ].join('\n');

      var rootEl = document.createElement('div');
      rootEl.className = 'root' + (detectDarkTheme() ? ' dark' : '');

      var bar = document.createElement('div');
      bar.className = 'bar';
      bar.innerHTML =
        '<div class="bar-actions">' +
          '<button class="btn" data-copy="1" title="复制选中内容">复制</button>' +
          '<span class="sep"></span>' +
          '<button class="btn primary" data-mode="quick-ask">✦ 随手问</button>' +
          '<button class="btn" data-qa="translate">翻译</button>' +
          '<button class="btn" data-qa="explain">解释</button>' +
          '<button class="btn" data-qa="summarize">总结</button>' +
          '<button class="btn" data-qa="polish">润色</button>' +
          '<span class="sep"></span>' +
          '<button class="btn toggle" id="dsh-ctx" aria-pressed="true" title="是否附带当前对话上下文">上下文</button>' +
          '<button class="btn toggle" id="dsh-client" title="切换模型">DeepSeek ▾</button>' +
          '<button class="btn" data-sidecar="1" title="在 pocketAI 小窗打开">↗ 小窗</button>' +
        '</div>' +
        '<form class="ask-form" id="dsh-ask-form">' +
          '<input class="ask-input" id="dsh-ask-input" type="text" placeholder="针对选中内容问一句… 回车发送" />' +
          '<button type="submit" class="btn primary sm">发送</button>' +
          '<button type="button" class="btn sm" id="dsh-ask-sidecar" title="在 pocketAI 独立小窗打开">↗ 小窗</button>' +
          '<button type="button" class="btn sm" id="dsh-ask-cancel" title="返回">×</button>' +
        '</form>';

      var card = document.createElement('div');
      card.className = 'card';

      var shelf = document.createElement('div');
      shelf.className = 'shelf';

      var toast = document.createElement('div');
      toast.className = 'toast';

      var modelMenu = document.createElement('div');
      modelMenu.className = 'model-menu';

      rootEl.append(bar, card, shelf, modelMenu, toast);
      shadow.append(style, rootEl);
      document.documentElement.appendChild(host);

      var ctxBtn = bar.querySelector('#dsh-ctx');
      var clientBtn = bar.querySelector('#dsh-client');
      var askForm = bar.querySelector('#dsh-ask-form');
      var askInput = bar.querySelector('#dsh-ask-input');
      var askSidecarBtn = bar.querySelector('#dsh-ask-sidecar');
      var askCancelBtn = bar.querySelector('#dsh-ask-cancel');

      function syncTheme() {
        rootEl.classList.toggle('dark', detectDarkTheme());
      }

      function currentClient() {
        return CLIENTS[clientIdx % CLIENTS.length];
      }

      function closeModelMenu() {
        modelMenu.classList.remove('open');
        modelMenuOnPick = null;
      }

      function openModelMenu(anchorEl, onPick) {
        if (modelMenu.classList.contains('open') && modelMenuOnPick === onPick) {
          closeModelMenu();
          return;
        }
        modelMenuOnPick = onPick;
        modelMenu.replaceChildren();
        for (var i = 0; i < CLIENTS.length; i++) {
          (function (idx, item) {
            var opt = document.createElement('button');
            opt.type = 'button';
            opt.className = 'model-opt' + (idx === clientIdx % CLIENTS.length ? ' active' : '');
            var nameSpan = document.createElement('span');
            nameSpan.textContent = item.name;
            var checkSpan = document.createElement('span');
            checkSpan.textContent = idx === clientIdx % CLIENTS.length ? '✓' : '';
            opt.append(nameSpan, checkSpan);
            opt.addEventListener('click', function () {
              clientIdx = idx;
              syncClientLabels();
              var cb = modelMenuOnPick;
              closeModelMenu();
              if (typeof cb === 'function') cb(item);
            });
            modelMenu.appendChild(opt);
          })(i, CLIENTS[i]);
        }
        modelMenu.classList.add('open');
        var ar = anchorEl.getBoundingClientRect();
        var mw = modelMenu.offsetWidth || 116;
        var mh = modelMenu.offsetHeight || 120;
        var left = Math.max(8, Math.min(window.innerWidth - mw - 8, Math.round(ar.right - mw)));
        var top = ar.top - mh - 6;
        if (top < 8) top = Math.min(window.innerHeight - mh - 8, ar.bottom + 6);
        modelMenu.style.left = left + 'px';
        modelMenu.style.top = Math.round(top) + 'px';
      }

      function syncClientLabels() {
        clientBtn.textContent = currentClient().name + ' ▾';
      }

      function showToast(msg) {
        toast.textContent = msg;
        toast.classList.add('open');
        if (toastTimer) clearTimeout(toastTimer);
        toastTimer = setTimeout(function () {
          toast.classList.remove('open');
        }, 2500);
      }

      function readDshComposerText() {
        var el = findDshComposer();
        if (!el) return '';
        var raw = (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT')
          ? (el.value || '')
          : (el.innerText || el.textContent || '');
        return raw.replace(/\u200b/g, '').trim();
      }

      function isOtherEditableFocused() {
        var sa = shadow.activeElement;
        if (sa && (sa.tagName === 'INPUT' || sa.tagName === 'TEXTAREA')) return true;
        var ae = document.activeElement;
        if (!ae || ae === document.body || ae === document.documentElement || ae === host) return false;
        var comp = findDshComposer();
        if (ae === comp || (ae.closest && ae.closest('[data-composer-input]'))) return false;
        if (ae.tagName === 'INPUT' || ae.tagName === 'TEXTAREA' || ae.isContentEditable) return true;
        return false;
      }

      function hasOpenAutocompletePopup() {
        var nodes = document.querySelectorAll('[role="listbox"], [role="menu"], [data-radix-popper-content-wrapper]');
        for (var i = 0; i < nodes.length; i++) {
          var r = nodes[i].getBoundingClientRect();
          if (r.width > 0 && r.height > 0) return true;
        }
        return false;
      }

      function syncActiveSuggRow() {
        var rows = shelf.querySelectorAll('.sugg-row');
        for (var i = 0; i < rows.length; i++) {
          rows[i].classList.toggle('active', i === activeSuggIdx);
        }
      }

      function adoptSuggestion(idx, shiftToSidecar) {
        var text = lastSuggestions[idx];
        if (!text) return;
        if (shiftToSidecar) {
          openInPocketAISidecar('question', text);
          return;
        }
        if (fillDshComposer(ctx, text)) {
          closeShelf();
          showToast('已填入输入框，按回车发送');
        } else {
          showToast('未定位到输入框');
        }
      }

      function toggleShelfManual() {
        if (shelf.classList.contains('open')) {
          closeShelf();
          return;
        }
        if (lastSuggestions.length && !predictBusy) {
          renderShelf(lastSuggestions, lastPredictMeta);
          return;
        }
        refreshPredictions(true);
      }

      function positionShelf() {
        if (!shelf.classList.contains('open')) return;
        var anchor =
          document.querySelector('[data-composer-card]') ||
          document.querySelector('[data-composer-seat]');
        if (anchor) {
          var rect = anchor.getBoundingClientRect();
          if (rect.width > 180 && rect.top > 80) {
            shelf.style.left = Math.round(rect.left) + 'px';
            shelf.style.width = Math.round(rect.width) + 'px';
            shelf.style.bottom = Math.max(88, Math.round(window.innerHeight - rect.top + 8)) + 'px';
            shelf.style.transform = 'none';
            return;
          }
        }
        shelf.style.left = '50%';
        shelf.style.width = Math.min(Math.round(window.innerWidth * 0.88), 720) + 'px';
        shelf.style.bottom = '108px';
        shelf.style.transform = 'translateX(-50%)';
      }

      function buildContextString() {
        var turns = collectDshTurns();
        if (!turns.length) return '';
        return turns
          .slice(-3)
          .map(function (t) {
            return (t.role === 'assistant' ? '助手' : '用户') + '：' + t.content;
          })
          .join('\n\n');
      }

      function closeBar() {
        barInputMode = false;
        bar.classList.remove('open', 'input-mode');
        closeModelMenu();
      }

      function closeCard() {
        answerReqId += 1;
        if (answerAbort) {
          answerAbort.abort();
          answerAbort = null;
        }
        card.classList.remove('open');
        closeModelMenu();
      }

      function closeShelf() {
        predictReqId += 1;
        predictBusy = false;
        if (predictAbort) {
          predictAbort.abort();
          predictAbort = null;
        }
        shelf.classList.remove('open');
        closeModelMenu();
      }

      function openInPocketAISidecar(action, customText, customInstruction, openUrl) {
        var c = currentClient();
        if (openUrl) {
          closeBar();
          return apiFetch('/ask', 'POST', {
            client: c.id,
            open_url: openUrl,
            session_mode: 'sidecar',
            source: 'dsh',
          }).then(function (res) {
            if (res && res.ok) {
              showToast('已在 pocketAI 打开该对话');
            } else {
              showToast('未能打开对话：' + ((res && res.error) || '请确认 pocketAI 已启动'));
            }
            return res;
          });
        }
        var text = customText || selectedText;
        if (!text) return Promise.resolve();
        var context = selectedContext || buildContextString();
        var payload = {
          client: c.id,
          action: action || 'question',
          instruction: customInstruction || undefined,
          text: text,
          context: context || undefined,
          include_context: includeCtx && !!context,
          session_mode: 'sidecar',
          source: 'dsh',
        };
        closeBar();
        return apiFetch('/ask', 'POST', payload).then(function (res) {
          if (res && res.ok) {
            showToast('已送入 pocketAI 小窗');
          } else {
            showToast('未能连接 pocketAI：' + ((res && res.error) || '请确认已启动'));
          }
          return res;
        });
      }

      function positionCardNear(rect) {
        var cardW = Math.min(Math.round(window.innerWidth * 0.92), 440);
        var left = rect
          ? Math.round(rect.left + rect.width / 2 - cardW / 2)
          : Math.round((window.innerWidth - cardW) / 2);
        left = Math.max(12, Math.min(window.innerWidth - cardW - 12, left));
        var top = rect ? Math.round(rect.bottom + 10) : 120;
        if (top + 280 > window.innerHeight - 16) {
          top = rect ? Math.max(14, Math.round(rect.top - 290)) : 80;
        }
        card.style.left = left + 'px';
        card.style.top = Math.max(12, top) + 'px';
      }

      function runQuickAnswer(action, customInstruction, isFollowup) {
        var text = (isFollowup && lastAnswerCtx) ? lastAnswerCtx.text : selectedText;
        if (!text) return;
        var baseContext = (isFollowup && lastAnswerCtx)
          ? lastAnswerCtx.context
          : (selectedContext || buildContextString());
        var useCtx = (isFollowup && lastAnswerCtx)
          ? lastAnswerCtx.includeCtx
          : (includeCtx && !!baseContext);
        var reqId = ++answerReqId;
        var c = currentClient();
        var label = isFollowup
          ? ((lastAnswerCtx && lastAnswerCtx.label) || '随手问')
          : (customInstruction ? '随手问' : (ACTION_LABELS[action] || '随手问'));

        if (!isFollowup) {
          qaTurns = [];
          lastConversationUrl = '';
          lastAnswerCtx = {
            action: action || 'question',
            instruction: customInstruction || '',
            label: label,
            text: text,
            context: baseContext,
            includeCtx: useCtx,
          };
        } else {
          qaTurns.push({ role: 'user', text: customInstruction });
        }

        // Compose context including prior Q&A turns in this floating card so follow-ups keep full context
        var fullContext = baseContext || '';
        if (isFollowup && qaTurns.length > 1) {
          var historyLines = [];
          for (var hi = 0; hi < qaTurns.length - 1; hi++) {
            var ht = qaTurns[hi];
            historyLines.push((ht.role === 'assistant' ? '助手' : '用户') + '：' + truncate(ht.text, 500));
          }
          var historyBlock = '【此前问答】\n' + historyLines.join('\n');
          fullContext = fullContext ? (fullContext + '\n\n' + historyBlock) : historyBlock;
          useCtx = true;
        }

        closeBar();
        renderAnswerCard({
          loading: true,
          label: label,
          clientName: c.name,
          useCtx: useCtx,
          quote: text,
          instruction: isFollowup ? '' : (customInstruction || ''),
          turns: qaTurns.slice(),
        });
        if (!isFollowup) {
          positionCardNear(lastSelRect);
        }
        card.classList.add('open');

        if (answerAbort) answerAbort.abort();
        answerAbort = typeof AbortController === 'function' ? new AbortController() : null;
        var mySignal = answerAbort ? answerAbort.signal : null;

        apiFetch('/quick-answer', 'POST', {
          client: c.id,
          action: isFollowup ? 'question' : (action || 'question'),
          instruction: customInstruction || undefined,
          text: text,
          context: fullContext || undefined,
          include_context: useCtx,
          provider: 'auto',
        }, mySignal, 36000).then(function (res) {
          if (reqId !== answerReqId || (res && res.aborted)) return;
          if (res && res.needs_user_action === 'login_or_verify') {
            if (isFollowup && qaTurns.length && qaTurns[qaTurns.length - 1].role === 'user') qaTurns.pop();
            renderAnswerCard({
              needsAuth: true,
              hint: res.hint || ('需要登录 ' + c.name),
              label: label,
              clientName: c.name,
              useCtx: useCtx,
              quote: text,
              instruction: isFollowup ? '' : (customInstruction || ''),
              turns: qaTurns.slice(),
            });
            return;
          }
          if (res && res.ok && res.answer) {
            if (res.conversation_url) lastConversationUrl = res.conversation_url;
            qaTurns.push({ role: 'assistant', text: res.answer });
            renderAnswerCard({
              answer: res.answer,
              provider: res.provider_used || ('web:' + c.id),
              latencyMs: res.latency_ms,
              label: label,
              clientName: c.name,
              useCtx: useCtx,
              quote: text,
              instruction: isFollowup ? '' : (customInstruction || ''),
              turns: qaTurns.slice(),
            });
          } else {
            if (isFollowup && qaTurns.length && qaTurns[qaTurns.length - 1].role === 'user') qaTurns.pop();
            renderAnswerCard({
              error: (res && (res.hint || res.error)) || '未能获取回复，可点右下角在小窗打开',
              label: label,
              clientName: c.name,
              useCtx: useCtx,
              quote: text,
              instruction: isFollowup ? '' : (customInstruction || ''),
              turns: qaTurns.slice(),
            });
          }
        });
      }

      function renderAnswerCard(state) {
        card.replaceChildren();

        var head = document.createElement('div');
        head.className = 'card-head';
        var titleWrap = document.createElement('div');
        titleWrap.className = 'card-title';
        var titleTxt = document.createElement('span');
        titleTxt.textContent = '✦ ' + state.label + ' · ' + state.clientName;
        titleWrap.appendChild(titleTxt);
        if (state.useCtx) {
          var ctxTag = document.createElement('span');
          ctxTag.className = 'tag';
          ctxTag.textContent = '含上下文';
          titleWrap.appendChild(ctxTag);
        }
        if (state.latencyMs && !state.loading) {
          var latTag = document.createElement('span');
          latTag.className = 'tag';
          latTag.textContent = (state.latencyMs / 1000).toFixed(1) + 's';
          titleWrap.appendChild(latTag);
        }

        var openSidecarHandler = function () {
          if (lastConversationUrl) {
            openInPocketAISidecar(null, null, null, lastConversationUrl);
          } else if (lastAnswerCtx) {
            openInPocketAISidecar(lastAnswerCtx.action, lastAnswerCtx.text, lastAnswerCtx.instruction);
          }
        };

        var ops = document.createElement('div');
        ops.className = 'card-ops';
        var openBtn = document.createElement('button');
        openBtn.type = 'button';
        openBtn.className = 'btn sm';
        openBtn.textContent = '↗ 小窗';
        openBtn.title = lastConversationUrl ? '在 pocketAI 中打开该对话' : '在 pocketAI 小窗打开';
        openBtn.addEventListener('click', openSidecarHandler);
        var xBtn = document.createElement('button');
        xBtn.type = 'button';
        xBtn.className = 'btn sm';
        xBtn.textContent = '×';
        xBtn.addEventListener('click', closeCard);
        ops.append(openBtn, xBtn);
        head.append(titleWrap, ops);
        card.appendChild(head);

        var quote = document.createElement('div');
        quote.className = 'card-quote';
        quote.textContent = (state.instruction ? '问：' + state.instruction + ' · ' : '') + '「' + truncate(state.quote, 90) + '」';
        card.appendChild(quote);

        var body = document.createElement('div');
        body.className = 'card-body';
        var turnsList = Array.isArray(state.turns) ? state.turns : [];
        for (var ti = 0; ti < turnsList.length; ti++) {
          var item = turnsList[ti];
          if (item.role === 'user') {
            var qEl = document.createElement('div');
            qEl.className = 'card-turn-q';
            qEl.textContent = '追问：' + item.text;
            body.appendChild(qEl);
          } else {
            var aWrap = document.createElement('div');
            aWrap.className = 'card-turn-a';
            renderSafeMarkdown(aWrap, item.text);
            body.appendChild(aWrap);
          }
        }

        if (state.loading) {
          var tip = document.createElement('div');
          tip.style.cssText = 'font-size:12px;color:var(--fg-dim);margin:6px 0 8px 0;';
          tip.textContent = '正在调用 ' + state.clientName + '…';
          var s1 = document.createElement('div');
          s1.className = 'shimmer';
          s1.style.marginBottom = '6px';
          var s2 = document.createElement('div');
          s2.className = 'shimmer';
          s2.style.width = '78%';
          body.append(tip, s1, s2);
        } else if (state.needsAuth) {
          var notice = document.createElement('div');
          notice.className = 'md-p';
          notice.textContent = state.hint;
          var authOps = document.createElement('div');
          authOps.style.cssText = 'display:flex;gap:6px;margin-top:8px;';
          var loginBtn = document.createElement('button');
          loginBtn.type = 'button';
          loginBtn.className = 'btn primary sm';
          loginBtn.textContent = '打开 ' + state.clientName + ' 登录';
          loginBtn.addEventListener('click', function () {
            apiFetch('/open-predict', 'POST', { client: currentClient().id });
          });
          var sideBtn = document.createElement('button');
          sideBtn.type = 'button';
          sideBtn.className = 'btn toggle';
          sideBtn.textContent = '在 pocketAI 小窗打开';
          sideBtn.addEventListener('click', function () {
            if (lastAnswerCtx) {
              openInPocketAISidecar(lastAnswerCtx.action, lastAnswerCtx.text, lastAnswerCtx.instruction);
            }
          });
          authOps.append(loginBtn, sideBtn);
          body.append(notice, authOps);
        } else if (state.error) {
          var errEl = document.createElement('div');
          errEl.className = 'md-p';
          errEl.style.color = 'var(--fg-muted)';
          errEl.textContent = state.error;
          body.appendChild(errEl);
        }
        card.appendChild(body);
        body.scrollTop = body.scrollHeight;

        var latestAnswer = '';
        for (var ai = turnsList.length - 1; ai >= 0; ai--) {
          if (turnsList[ai].role === 'assistant') {
            latestAnswer = turnsList[ai].text;
            break;
          }
        }

        if (!state.loading && latestAnswer) {
          var fuForm = document.createElement('form');
          fuForm.className = 'followup-form';
          var fuInput = document.createElement('input');
          fuInput.className = 'followup-input';
          fuInput.type = 'text';
          fuInput.placeholder = '继续追问… 回车发送';
          var fuBtn = document.createElement('button');
          fuBtn.type = 'submit';
          fuBtn.className = 'btn primary sm';
          fuBtn.textContent = '发送';
          fuForm.append(fuInput, fuBtn);
          fuForm.addEventListener('submit', function (ev) {
            ev.preventDefault();
            var q = fuInput.value.trim();
            if (!q) return;
            runQuickAnswer('question', q, true);
          });
          card.appendChild(fuForm);
        }

        if (!state.loading) {
          var foot = document.createElement('div');
          foot.className = 'card-foot';
          var fLeft = document.createElement('div');
          fLeft.className = 'card-foot-left';
          var fRight = document.createElement('div');
          fRight.className = 'card-foot-right';

          if (latestAnswer) {
            var copyBtn = document.createElement('button');
            copyBtn.type = 'button';
            copyBtn.className = 'btn sm';
            copyBtn.textContent = '复制';
            copyBtn.addEventListener('click', function () {
              copyText(latestAnswer).then(function (ok) {
                showToast(ok ? '已复制回答' : '复制失败');
              });
            });

            var fillBtn = document.createElement('button');
            fillBtn.type = 'button';
            fillBtn.className = 'btn sm';
            fillBtn.textContent = '填入输入框';
            fillBtn.addEventListener('click', function () {
              if (fillDshComposer(ctx, latestAnswer)) {
                showToast('已填入 DSH 输入框');
              } else {
                showToast('未定位到输入框');
              }
            });
            fLeft.append(copyBtn, fillBtn);
          }

          var switchBtn = document.createElement('button');
          switchBtn.type = 'button';
          switchBtn.className = 'btn sm';
          switchBtn.textContent = '换模型重答 ▾';
          switchBtn.addEventListener('click', function () {
            openModelMenu(switchBtn, function () {
              if (lastAnswerCtx) {
                runQuickAnswer(lastAnswerCtx.action, lastAnswerCtx.instruction, false);
              }
            });
          });

          var chatBtn = document.createElement('button');
          chatBtn.type = 'button';
          chatBtn.className = 'btn primary sm';
          chatBtn.textContent = '↗ 在 pocketAI 继续聊';
          chatBtn.addEventListener('click', openSidecarHandler);

          fRight.append(switchBtn, chatBtn);
          foot.append(fLeft, fRight);
          card.appendChild(foot);
        }
      }

      function providerLabel(meta) {
        if (predictBusy) return '思考中…';
        if (!meta || !meta.provider_used) return currentClient().name;
        if (meta.provider_used.indexOf('ollama:') === 0) return 'Ollama';
        if (meta.provider_used.indexOf('web:') === 0) {
          var cid = meta.provider_used.slice(4);
          var found = CLIENTS.find(function (c) { return c.id === cid; });
          return found ? found.name : '';
        }
        if (meta.provider_used === 'needs_auth') return '需登录';
        if (meta.provider_used === 'heuristic') return '默认建议';
        return '';
      }

      function renderShelf(suggestions, meta) {
        shelf.replaceChildren();

        var head = document.createElement('div');
        head.className = 'shelf-head';
        var left = document.createElement('div');
        left.className = 'shelf-left';
        var lab = document.createElement('span');
        lab.className = 'shelf-label';
        lab.textContent = '✦ 下一步建议';
        left.appendChild(lab);

        var pText = providerLabel(meta);
        if (pText) {
          var pTag = document.createElement('span');
          pTag.className = 'tag';
          pTag.textContent = pText;
          left.appendChild(pTag);
        }

        var right = document.createElement('div');
        right.className = 'shelf-right';

        var autoBtn = document.createElement('button');
        autoBtn.type = 'button';
        autoBtn.className = 'btn toggle sm';
        autoBtn.setAttribute('aria-pressed', String(autoPredict));
        autoBtn.textContent = '自动';
        autoBtn.title = '对话结束时自动预测下一步';
        autoBtn.addEventListener('click', function () {
          autoPredict = !autoPredict;
          autoBtn.setAttribute('aria-pressed', String(autoPredict));
        });

        var modelBtn = document.createElement('button');
        modelBtn.type = 'button';
        modelBtn.className = 'btn toggle sm';
        modelBtn.textContent = currentClient().name + ' ▾';
        modelBtn.title = '选择模型';
        modelBtn.addEventListener('click', function () {
          openModelMenu(modelBtn, function () {
            refreshPredictions(true);
          });
        });

        var refBtn = document.createElement('button');
        refBtn.type = 'button';
        refBtn.className = 'btn sm';
        refBtn.textContent = '↻';
        refBtn.title = '重新预测';
        refBtn.addEventListener('click', function () {
          refreshPredictions(true);
        });

        var closeBtn = document.createElement('button');
        closeBtn.type = 'button';
        closeBtn.className = 'btn sm';
        closeBtn.textContent = '×';
        closeBtn.title = '收起建议';
        closeBtn.addEventListener('click', closeShelf);

        right.append(autoBtn, modelBtn, refBtn, closeBtn);
        head.append(left, right);
        shelf.appendChild(head);

        if (predictBusy) {
          var l1 = document.createElement('div');
          l1.className = 'shimmer';
          var l2 = document.createElement('div');
          l2.className = 'shimmer';
          l2.style.width = '86%';
          shelf.append(l1, l2);
        } else if (meta && meta.needs_user_action === 'login_or_verify') {
          var authRow = document.createElement('div');
          authRow.className = 'shelf-notice';
          var msgSpan = document.createElement('span');
          msgSpan.textContent = meta.hint || ('需要登录 ' + currentClient().name);
          var loginBtn = document.createElement('button');
          loginBtn.type = 'button';
          loginBtn.className = 'btn primary sm';
          loginBtn.textContent = '打开登录';
          loginBtn.addEventListener('click', function () {
            apiFetch('/open-predict', 'POST', { client: currentClient().id });
          });
          authRow.append(msgSpan, loginBtn);
          shelf.appendChild(authRow);
        } else if (meta && meta.provider_used === 'disabled') {
          var disRow = document.createElement('div');
          disRow.className = 'shelf-notice';
          var disSpan = document.createElement('span');
          disSpan.textContent = '自动预测已关闭';
          var goBtn = document.createElement('button');
          goBtn.type = 'button';
          goBtn.className = 'btn primary sm';
          goBtn.textContent = '用 ' + currentClient().name + ' 预测';
          goBtn.addEventListener('click', function () {
            refreshPredictions(true);
          });
          disRow.append(disSpan, goBtn);
          shelf.appendChild(disRow);
        } else if (suggestions && suggestions.length) {
          activeSuggIdx = 0;
          var list = document.createElement('div');
          list.className = 'shelf-list';
          for (var i = 0; i < suggestions.length; i++) {
            (function (idx, text) {
              var row = document.createElement('div');
              row.className = 'sugg-row' + (idx === 0 ? ' active' : '');
              row.setAttribute('role', 'button');
              row.setAttribute('tabindex', '0');

              var num = document.createElement('span');
              num.className = 'sugg-num';
              num.textContent = String(idx + 1);

              var txt = document.createElement('span');
              txt.className = 'sugg-text';
              txt.textContent = text;

              var kbd = document.createElement('span');
              kbd.className = 'sugg-kbd';
              kbd.textContent = 'Tab';

              var side = document.createElement('button');
              side.type = 'button';
              side.className = 'sugg-sidecar';
              side.textContent = '↗';
              side.title = '送入 pocketAI 独立槽';
              side.addEventListener('click', function (ev) {
                ev.stopPropagation();
                openInPocketAISidecar('question', text);
              });

              row.addEventListener('mouseenter', function () {
                activeSuggIdx = idx;
                syncActiveSuggRow();
              });
              row.addEventListener('click', function (ev) {
                adoptSuggestion(idx, !!(ev && ev.shiftKey));
              });
              row.addEventListener('keydown', function (ev) {
                if (ev.key === 'Enter' || ev.key === ' ') {
                  ev.preventDefault();
                  adoptSuggestion(idx, !!(ev && ev.shiftKey));
                }
              });

              row.append(num, txt, kbd, side);
              list.appendChild(row);
            })(i, suggestions[i]);
          }
          shelf.appendChild(list);
        }

        shelf.classList.add('open');
        positionShelf();
      }

      function refreshPredictions(userInitiated) {
        if (predictBusy && !userInitiated) return;
        var turns = collectDshTurns();
        if (!turns.length) {
          if (!userInitiated) return;
          showToast('当前对话暂无内容，请先发送一条消息');
          return;
        }
        if (predictAbort) predictAbort.abort();
        predictAbort = typeof AbortController === 'function' ? new AbortController() : null;
        var mySignal = predictAbort ? predictAbort.signal : null;
        var reqId = ++predictReqId;
        predictBusy = true;
        renderShelf([], { provider_used: '' });

        apiFetch('/complete', 'POST', {
          mode: 'next_prompts',
          conversation: turns,
          count: 3,
          client: currentClient().id,
          user_initiated: !!userInitiated,
        }, mySignal, 30000).then(function (res) {
          if (reqId !== predictReqId || (res && res.aborted)) return;
          predictBusy = false;
          if (!res || !res.ok) {
            closeShelf();
            if (userInitiated) showToast((res && res.error) || '预测暂不可用，请确认 pocketAI 已运行');
            return;
          }
          if (res.provider_used === 'cancelled' || res.provider_used === 'cooldown' || (res.provider_used === 'disabled' && !userInitiated)) {
            if (!lastSuggestions.length) closeShelf();
            return;
          }
          lastSuggestions = Array.isArray(res.suggestions) ? res.suggestions : [];
          lastPredictMeta = res;
          if (lastSuggestions.length || res.needs_user_action || res.provider_used === 'disabled') {
            renderShelf(lastSuggestions, res);
          } else {
            closeShelf();
            if (userInitiated) showToast(res.hint || '暂未生成有效建议');
          }
        });
      }

      // Event wiring: Selection bar
      bar.addEventListener('mousedown', function (e) {
        if (e.target && e.target.tagName === 'INPUT') return;
        e.preventDefault();
      });

      bar.addEventListener('click', function (e) {
        var btn = e.target && e.target.closest ? e.target.closest('button') : null;
        if (!btn) return;
        if (btn.id === 'dsh-ctx') {
          includeCtx = !includeCtx;
          ctxBtn.setAttribute('aria-pressed', String(includeCtx));
          return;
        }
        if (btn.id === 'dsh-client') {
          openModelMenu(clientBtn, null);
          return;
        }
        if (btn.getAttribute('data-copy') === '1') {
          var toCopy = selectedText;
          closeBar();
          copyText(toCopy).then(function (ok) {
            showToast(ok ? '已复制' : '复制失败');
          });
          return;
        }
        if (btn.getAttribute('data-mode') === 'quick-ask') {
          barInputMode = true;
          bar.classList.add('input-mode');
          askInput.value = '';
          setTimeout(function () { askInput.focus(); }, 10);
          return;
        }
        if (btn.getAttribute('data-sidecar') === '1') {
          openInPocketAISidecar('question');
          return;
        }
        var qa = btn.getAttribute('data-qa');
        if (qa) {
          runQuickAnswer(qa, '');
        }
      });

      askForm.addEventListener('submit', function (e) {
        e.preventDefault();
        var q = askInput.value.trim();
        if (!q) {
          runQuickAnswer('explain', '');
          return;
        }
        runQuickAnswer('question', q);
      });

      askSidecarBtn.addEventListener('click', function () {
        var q = askInput.value.trim();
        openInPocketAISidecar('question', selectedText, q || undefined);
      });

      askCancelBtn.addEventListener('click', function () {
        barInputMode = false;
        bar.classList.remove('input-mode');
      });

      function onMouseUp(e) {
        if (host.contains(e.target)) return;
        setTimeout(function () {
          if (barInputMode) return;
          var sel = window.getSelection();
          if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
            closeBar();
            return;
          }
          var anchorNode = sel.anchorNode;
          var anchorEl = anchorNode && anchorNode.nodeType === 1 ? anchorNode : anchorNode && anchorNode.parentElement;
          if (anchorEl && anchorEl.closest && anchorEl.closest('input, textarea, [data-composer-input]')) {
            closeBar();
            return;
          }
          var txt = sel.toString().trim();
          if (txt.length < 2 || txt.length > 12000) {
            closeBar();
            return;
          }
          var rect = sel.getRangeAt(0).getBoundingClientRect();
          if (!rect || (!rect.width && !rect.height)) return;
          selectedText = txt;
          selectedContext = buildContextString();
          lastSelRect = { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width, height: rect.height };
          syncTheme();
          syncClientLabels();
          bar.classList.add('open');
          var w = bar.offsetWidth || 380;
          var left = Math.max(10, Math.min(window.innerWidth - w - 10, Math.round(rect.left + rect.width / 2 - w / 2)));
          var top = rect.top - 44;
          if (top < 10) top = rect.bottom + 10;
          bar.style.left = left + 'px';
          bar.style.top = Math.max(10, Math.round(top)) + 'px';
        }, 20);
      }

      function onMouseDown(e) {
        if (!host.contains(e.target)) {
          closeBar();
          closeModelMenu();
        }
      }

      function onKeyDown(e) {
        if (e.isComposing || e.keyCode === 229) return;
        if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && (e.key === 'p' || e.key === 'P' || e.code === 'KeyP')) {
          e.preventDefault();
          e.stopPropagation();
          toggleShelfManual();
          return;
        }
        if (e.key === 'Escape') {
          if (modelMenu.classList.contains('open')) closeModelMenu();
          else if (bar.classList.contains('open')) closeBar();
          else if (card.classList.contains('open')) closeCard();
          else if (shelf.classList.contains('open')) closeShelf();
          return;
        }
        if (
          shelf.classList.contains('open') &&
          lastSuggestions.length > 0 &&
          !predictBusy &&
          !bar.classList.contains('open') &&
          !card.classList.contains('open') &&
          !modelMenu.classList.contains('open') &&
          !e.shiftKey &&
          !e.ctrlKey &&
          !e.altKey &&
          !e.metaKey &&
          !isOtherEditableFocused() &&
          !hasOpenAutocompletePopup() &&
          readDshComposerText().length === 0
        ) {
          if (e.key === 'Tab') {
            e.preventDefault();
            e.stopPropagation();
            adoptSuggestion(activeSuggIdx, false);
            return;
          }
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            e.stopPropagation();
            activeSuggIdx = (activeSuggIdx + 1) % lastSuggestions.length;
            syncActiveSuggRow();
            return;
          }
          if (e.key === 'ArrowUp') {
            e.preventDefault();
            e.stopPropagation();
            activeSuggIdx = (activeSuggIdx - 1 + lastSuggestions.length) % lastSuggestions.length;
            syncActiveSuggRow();
            return;
          }
        }
      }

      document.addEventListener('mouseup', onMouseUp);
      document.addEventListener('mousedown', onMouseDown);
      document.addEventListener('keydown', onKeyDown, true);
      window.addEventListener('resize', positionShelf);

      var composerRO = null;
      var observedComposer = null;
      function bindComposerObserver() {
        var cardEl = document.querySelector('[data-composer-card]') || document.querySelector('[data-composer-seat]');
        if (cardEl && cardEl !== observedComposer && typeof ResizeObserver === 'function') {
          if (composerRO) composerRO.disconnect();
          observedComposer = cardEl;
          composerRO = new ResizeObserver(positionShelf);
          composerRO.observe(cardEl);
        }
      }
      bindComposerObserver();

      function checkTurnEnd() {
        syncTheme();
        bindComposerObserver();
        var sid = getActiveMainSessionId(ctx);
        if (sid && sid !== lastSessionId) {
          lastSessionId = sid;
          lastAssistantHash = '';
          lastSuggestions = [];
          lastPredictMeta = null;
          closeShelf();
          closeCard();
        }
        var streaming = isDshStreaming(ctx);
        if (streaming) {
          wasStreaming = true;
          return;
        }
        var justFinished = wasStreaming;
        wasStreaming = false;
        if (!autoPredict) return;
        if (settleTimer) clearTimeout(settleTimer);
        settleTimer = setTimeout(function () {
          if (isDshStreaming(ctx)) return;
          var turns = collectDshTurns();
          if (!turns.length) return;
          var last = turns[turns.length - 1];
          if (last.role !== 'assistant' || last.content.length < 16) return;
          var hash = (sid || '') + ':' + last.content.length + ':' + last.content.slice(0, 64) + ':' + last.content.slice(-24);
          if (hash === lastAssistantHash) return;
          lastAssistantHash = hash;
          // Auto-trigger immediately after a live reply completes (or on new turn arrival).
          if (justFinished || turns.length >= 2) {
            refreshPredictions(false);
          }
        }, justFinished ? 650 : 1200);
      }

      var checkRaf = 0;
      function scheduleCheckTurnEnd() {
        if (checkRaf) return;
        if (typeof requestAnimationFrame === 'function') {
          checkRaf = requestAnimationFrame(function () {
            checkRaf = 0;
            checkTurnEnd();
          });
        } else {
          checkTurnEnd();
        }
      }

      var observer = new MutationObserver(scheduleCheckTurnEnd);
      if (document.body) {
        observer.observe(document.body, {
          childList: true,
          subtree: true,
          attributes: true,
          attributeFilter: ['data-streaming', 'data-chat-running', 'data-conversation-session', 'data-theme', 'class'],
        });
      }

      // Also subscribe to DSH native session running status when available
      var disposeSessionSub = null;
      try {
        var sessionsSvc = safeCtxGet(ctx, 'sessions');
        if (sessionsSvc && sessionsSvc.list && typeof sessionsSvc.list.subscribe === 'function') {
          disposeSessionSub = sessionsSvc.list.subscribe(checkTurnEnd);
        }
      } catch (_) {}

      apiFetch('/health', 'GET').then(function (h) {
        if (h && h.ok) {
          bridgeConnected = true;
          bridgePort = h.port || 0;
        }
      });

      window.__pocketaiDshStatus = {
        mounted: true,
        version: '2.2.4',
        apiBase: API_BASE,
        connected: function () { return bridgeConnected; },
        port: function () { return bridgePort; },
        triggerPredict: toggleShelfManual,
        collectTurns: collectDshTurns,
        isStreaming: function () { return isDshStreaming(ctx); },
      };

      return function dispose() {
        if (toastTimer) clearTimeout(toastTimer);
        if (settleTimer) clearTimeout(settleTimer);
        if (checkRaf && typeof cancelAnimationFrame === 'function') {
          cancelAnimationFrame(checkRaf);
          checkRaf = 0;
        }
        if (composerRO) composerRO.disconnect();
        if (typeof disposeSessionSub === 'function') disposeSessionSub();
        observer.disconnect();
        document.removeEventListener('mouseup', onMouseUp);
        document.removeEventListener('mousedown', onMouseDown);
        document.removeEventListener('keydown', onKeyDown, true);
        window.removeEventListener('resize', positionShelf);
        host.remove();
        window.__pocketaiDshStatus = { mounted: false, version: '2.2.4', apiBase: API_BASE };
      };
    }

    function apply(ctx) {
      var dispose = mountOverlay(ctx);
      if (ctx && typeof ctx.effect === 'function') {
        ctx.effect(function () {
          return dispose;
        }, 'dsh-plugin-pocketai: client overlay');
        return;
      }
      return dispose;
    }

    exports.name = 'dsh-plugin-pocketai';
    exports.inject = [];
    exports.apply = apply;

    return module.exports;
  },
});
