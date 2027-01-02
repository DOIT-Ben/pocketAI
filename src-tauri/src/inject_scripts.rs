/// Injects synchronous initial boot state (`window.__POCKETAI_BOOT__`, forced `data-theme`,
/// and Windows custom frame marker) before first paint to prevent theme/layout flashes.
pub(crate) fn boot_init_script(theme: &str, boot_json: &str, win_frame: bool) -> String {
    let theme_js = match theme {
        "light" => "el.dataset.theme='light';",
        "dark" => "el.dataset.theme='dark';",
        _ => "",
    };
    let frame_js = if win_frame {
        "el.dataset.winFrame='true';"
    } else {
        ""
    };
    format!(
        "(function(){{window.__POCKETAI_BOOT__={boot_json};function a(){{var el=document.documentElement;if(!el)return;{frame_js}{theme_js}}}if(document.documentElement){{a();}}else{{document.addEventListener('readystatechange',a,{{once:true}});}}}})();"
    )
}

#[cfg(windows)]
pub(crate) fn site_corner_clip_script(initial_radius: u32) -> String {
    format!(
        r#"(function(){{
  if (window !== window.top) return;
  if (window.__pocketaiSetCornerRadius) {{
    window.__pocketaiSetCornerRadius({initial_radius});
    return;
  }}
  var curRadius = {initial_radius};
  var htmlTransEl = null;
  var clipEl = null;
  var bodyBgEl = null;
  var syncScheduled = false;
  var booted = false;
  var inlineStyles = [];

  function findNonce() {{
    var n = document.querySelector('style[nonce],script[nonce]');
    return n ? (n.nonce || n.getAttribute('nonce') || '') : '';
  }}

  function ensureStyle(id) {{
    var el = document.getElementById(id);
    if (!el) {{
      el = document.createElement('style');
      el.id = id;
      var nonce = findNonce();
      if (nonce) el.setAttribute('nonce', nonce);
    }}
    if (!el.isConnected) {{
      var parent = document.head || document.documentElement;
      if (parent) parent.appendChild(el);
    }}
    return el;
  }}

  function isColored(c) {{
    if (!c || c === 'transparent') return false;
    return !/^rgba\([^)]*,\s*0(?:\.0+)?\s*\)$/i.test(c);
  }}

  function syncSiteBg() {{
    syncScheduled = false;
    if (curRadius <= 0 || !document.documentElement) {{
      if (bodyBgEl) bodyBgEl.textContent = '';
      return;
    }}
    htmlTransEl = ensureStyle('__pocketai_html_transparent__');
    bodyBgEl = ensureStyle('__pocketai_body_bg__');
    bodyBgEl.disabled = true;
    htmlTransEl.disabled = true;
    var hBg = '';
    var scheme = '';
    try {{
      var hs = getComputedStyle(document.documentElement);
      hBg = hs.backgroundColor;
      scheme = (hs.colorScheme || '').trim().toLowerCase();
    }} catch (_) {{}}
    htmlTransEl.disabled = false;
    var bBg = '';
    var bOverflow = '';
    try {{
      if (document.body) {{
        var bs = getComputedStyle(document.body);
        bBg = bs.backgroundColor;
        bOverflow = bs.overflowY;
      }}
    }} catch (_) {{}}
    var rules = '';
    if (isColored(hBg) && !isColored(bBg)) {{
      rules = 'body{{background-color:' + hBg + ';}}';
    }} else if (!isColored(hBg) && !isColored(bBg) && scheme.indexOf('dark') !== 0) {{
      rules = 'body{{background-color:#ffffff;}}';
    }}
    if (document.body && bOverflow === 'visible') {{
      rules += 'body{{overflow-y:auto;overflow-x:hidden;}}';
    }}
    if (bodyBgEl.textContent !== rules) bodyBgEl.textContent = rules;
    bodyBgEl.disabled = false;
  }}

  function scheduleSyncBg() {{
    if (syncScheduled) return;
    syncScheduled = true;
    Promise.resolve().then(syncSiteBg);
  }}

  function setInline(el, name, value) {{
    var st = el.style;
    var prev = st.getPropertyValue(name), priority = st.getPropertyPriority(name);
    st.setProperty(name, value, 'important');
    inlineStyles.push([el, name, prev, priority, st.getPropertyValue(name)]);
  }}

  function restoreInline() {{
    for (var [el,name,value,priority,ours] of inlineStyles) {{
      var st = el.style;
      if (st.getPropertyValue(name) === ours && st.getPropertyPriority(name) === 'important') {{
        st.setProperty(name, value, priority);
      }}
    }}
    inlineStyles = [];
  }}

  function applyInlineFallback(r) {{
    var root = document.documentElement;
    setInline(root, 'background-color', 'transparent');
    setInline(root, 'background-image', 'linear-gradient(transparent,transparent)');
    setInline(root, 'height', '100%');
    setInline(root, 'overflow', 'hidden');
    if (document.body) {{
      setInline(document.body, 'height', '100%');
      setInline(document.body, 'clip-path', 'inset(0px round 0px 0px ' + r + 'px ' + r + 'px)');
    }}
  }}

  function applyRadius(r) {{
    var next = Number(r) > 0 ? Math.round(Number(r)) : 0;
    if (next === curRadius && clipEl && clipEl.isConnected && htmlTransEl.isConnected &&
        bodyBgEl.isConnected && (next === 0 || (clipEl.sheet && clipEl.textContent))) return;
    curRadius = next;
    if (!document.documentElement) return;
    restoreInline();
    htmlTransEl = ensureStyle('__pocketai_html_transparent__');
    clipEl = ensureStyle('__pocketai_corner_clip__');
    bodyBgEl = ensureStyle('__pocketai_body_bg__');
    if (curRadius > 0) {{
      htmlTransEl.textContent = 'html{{background-color:transparent!important;background-image:linear-gradient(transparent,transparent)!important;}}';
      clipEl.textContent = 'html{{height:100%!important;overflow:hidden!important;}}body{{height:100%!important;margin:0;clip-path:inset(0px round 0px 0px ' + curRadius + 'px ' + curRadius + 'px)!important;}}';
      if (!clipEl.sheet) applyInlineFallback(curRadius);
      scheduleSyncBg();
    }} else {{
      htmlTransEl.textContent = '';
      clipEl.textContent = '';
      bodyBgEl.textContent = '';
    }}
  }}

  window.__pocketaiSetCornerRadius = applyRadius;

  function boot() {{
    if (!document.documentElement) return;
    applyRadius(curRadius);
    if (booted) return;
    booted = true;
    if (typeof MutationObserver !== 'undefined') {{
      var obs = new MutationObserver(scheduleSyncBg);
      obs.observe(document.documentElement, {{
        attributes: true,
        attributeFilter: ['class', 'style', 'data-theme', 'data-color-mode']
      }});
    }}
    if (typeof window.matchMedia === 'function') {{
      try {{
        var mq = window.matchMedia('(prefers-color-scheme: dark)');
        if (mq.addEventListener) mq.addEventListener('change', scheduleSyncBg);
      }} catch (_) {{}}
    }}
  }}

  if (document.documentElement) {{
    boot();
  }}
  document.addEventListener('DOMContentLoaded', function() {{
    boot();
    scheduleSyncBg();
  }}, {{ once: true }});
  window.addEventListener('load', function() {{
    boot();
    scheduleSyncBg();
  }}, {{ once: true }});
}})();"#
    )
}
