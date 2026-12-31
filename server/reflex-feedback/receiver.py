#!/usr/bin/env python3
"""pocketAI private feedback receiver + authenticated admin inbox on 127.0.0.1:8787.

- Public endpoint: POST /feedback (mapped from /reflex/feedback by nginx)
  Backward compatible with plain-text v1 payloads; adds tags + up to 3 magic-verified images.
- Private admin endpoints (HTTP Basic Auth, fail-closed if ADMIN_PASSWORD is unset):
  GET  /admin/                   Single-page private feedback inbox UI
  GET  /admin/api/items          List all feedback items (including legacy JSONL records)
  POST /admin/api/status         Toggle item status ("open" | "resolved")
  GET  /admin/img/<filename>     Serve private uploaded screenshot with strict filename allowlist
"""

import base64
import gzip
import hmac
import ipaddress
import json
import os
import re
import secrets
import socket
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOCK = threading.Lock()
RECENT = {}
_ITEMS_CACHE = {"key": None, "items": None, "json": None, "gzip": None}
_UPLOAD_CACHE = {"path": None, "mtime_ns": None, "bytes": 0}
WINDOW_SECONDS = 3600.0
try:
    LIMIT_PER_WINDOW = max(1, int(os.environ.get("REFLEX_FEEDBACK_LIMIT", "10")))
except ValueError:
    LIMIT_PER_WINDOW = 10

MAX_BYTES = 4 * 1024 * 1024  # 4 MiB JSON body (up to 3 compressed screenshots)
MAX_IMAGE_COUNT = 3
MAX_IMAGE_BYTES = 700 * 1024  # 700 KiB decoded per image
MAX_STORE_BYTES = 16 * 1024 * 1024  # 16 MiB JSONL
MAX_UPLOAD_DIR_BYTES = 200 * 1024 * 1024  # 200 MiB total uploads
MAX_RECENT_KEYS = 512
READ_TIMEOUT_SECONDS = 12

STORE = os.environ.get("REFLEX_FEEDBACK_STORE", "/opt/reflex-feedback/feedback.jsonl")
STATUS_STORE = os.environ.get("REFLEX_FEEDBACK_STATUS", "/opt/reflex-feedback/status.json")
UPLOAD_DIR = os.environ.get("REFLEX_FEEDBACK_UPLOADS", "/opt/reflex-feedback/uploads")
ADMIN_USER = os.environ.get("ADMIN_USER", "doitben")
ADMIN_PASSWORD = os.environ.get("ADMIN_PASSWORD", "")

IMG_NAME_RE = re.compile(r"^FB-\d{8}-[0-9A-F]{6}_[1-3]\.(png|jpg|webp)$")
ID_RE = re.compile(r"^(FB-\d{8}-[0-9A-F]{6}|LEGACY-\d{3,6})$")
EXT_MIME = {
    "png": "image/png",
    "jpg": "image/jpeg",
    "webp": "image/webp",
}


def valid_ip(value):
    if not isinstance(value, str) or not value or len(value) > 64:
        return False
    try:
        ipaddress.ip_address(value)
    except ValueError:
        return False
    return True


def logged_ip(peer, forwarded):
    return forwarded if valid_ip(forwarded) else (peer or "unknown")


def rate_key(peer, forwarded):
    """Use X-Real-IP for per-visitor rate limiting only when proxied from loopback nginx."""
    if peer in ("127.0.0.1", "::1") and valid_ip(forwarded):
        return forwarded
    return peer or "unknown"


def _fresh(hits, now):
    return [item for item in hits if now - item < WINDOW_SECONDS]


def detect_image_ext(raw_bytes):
    if len(raw_bytes) < 12:
        return None
    if raw_bytes.startswith(b"\x89PNG\r\n\x1a\n"):
        return "png"
    if raw_bytes.startswith(b"\xff\xd8\xff"):
        return "jpg"
    if raw_bytes[:4] == b"RIFF" and raw_bytes[8:12] == b"WEBP":
        return "webp"
    return None


def _stat_sig(path):
    try:
        st = os.stat(path)
        return (path, st.st_mtime_ns, st.st_size, st.st_ino)
    except OSError:
        return (path, -1, -1)


def _dir_mtime_ns(path):
    try:
        return os.stat(path).st_mtime_ns
    except OSError:
        return -1


def dir_size_bytes(path):
    """O(1) cached upload directory byte total, auto-resyncing on any external dir mtime change."""
    mtime_ns = _dir_mtime_ns(path)
    if (
        _UPLOAD_CACHE["path"] == path
        and _UPLOAD_CACHE["mtime_ns"] == mtime_ns
        and mtime_ns >= 0
    ):
        return _UPLOAD_CACHE["bytes"]
    total = 0
    try:
        with os.scandir(path) as it:
            for entry in it:
                if entry.is_file(follow_symlinks=False):
                    try:
                        total += entry.stat(follow_symlinks=False).st_size
                    except OSError:
                        pass
    except OSError:
        _UPLOAD_CACHE["path"] = path
        _UPLOAD_CACHE["mtime_ns"] = -1
        _UPLOAD_CACHE["bytes"] = 0
        return 0
    _UPLOAD_CACHE["path"] = path
    _UPLOAD_CACHE["mtime_ns"] = _dir_mtime_ns(path)
    _UPLOAD_CACHE["bytes"] = total
    return total


def _record_upload_delta(path, added_bytes):
    """Increment cached upload total in O(1) after writing new files under LOCK."""
    if _UPLOAD_CACHE["path"] == path and _UPLOAD_CACHE["mtime_ns"] is not None and _UPLOAD_CACHE["mtime_ns"] >= 0:
        _UPLOAD_CACHE["bytes"] += added_bytes
        _UPLOAD_CACHE["mtime_ns"] = _dir_mtime_ns(path)
    else:
        _UPLOAD_CACHE["mtime_ns"] = None


def _invalidate_items_cache():
    _ITEMS_CACHE["key"] = None
    _ITEMS_CACHE["items"] = None
    _ITEMS_CACHE["json"] = None
    _ITEMS_CACHE["gzip"] = None


def load_status_map():
    try:
        with open(STATUS_STORE, "r", encoding="utf-8") as fh:
            data = json.load(fh)
            if isinstance(data, dict):
                return {str(k): str(v) for k, v in data.items() if v in ("open", "resolved")}
    except OSError:
        pass
    except ValueError:
        pass
    return {}


def save_status_map(mapping):
    parent = os.path.dirname(STATUS_STORE) or "."
    os.makedirs(parent, exist_ok=True)
    tmp = f"{STATUS_STORE}.tmp.{secrets.token_hex(4)}"
    payload = json.dumps(mapping, ensure_ascii=False, indent=2).encode("utf-8")
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0), 0o600)
    try:
        with os.fdopen(fd, "wb") as fh:
            fh.write(payload)
        os.replace(tmp, STATUS_STORE)
    except OSError:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise
    # Called under LOCK. Keep the sorted JSONL projection, never the old
    # response. A changed store signature still forces a full rebuild.
    if _ITEMS_CACHE["key"] is not None:
        _ITEMS_CACHE.update(key=(_ITEMS_CACHE["key"][0], None), json=None, gzip=None)


def _items_cache_entry():
    """Return cached (items, raw_json_bytes, gzip_bytes), auto-invalidated by file mtime+size."""
    key = (_stat_sig(STORE), _stat_sig(STATUS_STORE))
    if _ITEMS_CACHE["key"] == key and _ITEMS_CACHE["items"] is not None:
        return _ITEMS_CACHE["items"], _ITEMS_CACHE["json"], _ITEMS_CACHE["gzip"]

    statuses = load_status_map()
    old = _ITEMS_CACHE["key"]
    if old is not None and old[0] == key[0] and _ITEMS_CACHE["items"] is not None:
        items = []
        for item in _ITEMS_CACHE["items"]:
            status = statuses.get(item["id"], "open")
            items.append(item if item["status"] == status else dict(item, status=status))
    else:
        items = _read_items(statuses)
    raw_json = json.dumps({"items": items}, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    gz_json = gzip.compress(raw_json, compresslevel=5) if len(raw_json) >= 512 else None
    _ITEMS_CACHE["key"] = key
    _ITEMS_CACHE["items"] = items
    _ITEMS_CACHE["json"] = raw_json
    _ITEMS_CACHE["gzip"] = gz_json
    return items, raw_json, gz_json


def _read_items(statuses):
    items = []
    try:
        with open(STORE, "r", encoding="utf-8") as fh:
            for idx, line in enumerate(fh, start=1):
                line = line.strip()
                if not line:
                    continue
                try:
                    obj = json.loads(line)
                except ValueError:
                    continue
                if not isinstance(obj, dict):
                    continue
                item_id = obj.get("id")
                if not isinstance(item_id, str) or not item_id:
                    item_id = f"LEGACY-{idx:03d}"
                items.append(
                    {
                        "id": item_id,
                        "time": int(obj.get("time") or 0),
                        "status": statuses.get(item_id, "open"),
                        "app": str(obj.get("app") or "pocketAI"),
                        "version": str(obj.get("version") or ""),
                        "category": str(obj.get("category") or "问题"),
                        "tags": obj.get("tags") if isinstance(obj.get("tags"), list) else [],
                        "text": str(obj.get("text") or ""),
                        "contact": str(obj.get("contact") or ""),
                        "images": obj.get("images") if isinstance(obj.get("images"), list) else [],
                        "ip": str(obj.get("ip") or ""),
                    }
                )
    except OSError:
        pass
    items.sort(key=lambda x: x["time"], reverse=True)
    return items


def load_all_items():
    items, _, _ = _items_cache_entry()
    return items


ADMIN_HTML = r"""<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>pocketAI 反馈收件箱（私密）</title>
<style>
:root{--bg:#f7f8fa;--card:#fff;--line:#e7e9ef;--fg:#1c1e24;--dim:#6f7380;--accent:#5e84eb;--accent-soft:rgba(94,132,235,.11);--ok:#27945e;--ok-soft:rgba(39,148,94,.11)}
*{box-sizing:border-box;margin:0}
body{font:14px/1.55 -apple-system,BlinkMacSystemFont,"Segoe UI","Microsoft YaHei UI",sans-serif;background:var(--bg);color:var(--fg);padding:24px 16px 48px}
.wrap{max-width:920px;margin:0 auto}
header{display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:12px;margin-bottom:18px}
h1{font-size:20px;font-weight:650;letter-spacing:-.01em}
.sub{font-size:12.5px;color:var(--dim)}
.toolbar{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-bottom:16px}
.pill{border:1px solid var(--line);background:var(--card);color:var(--dim);padding:5px 12px;border-radius:8px;font-size:12.5px;cursor:pointer;transition:.12s}
.pill:hover{color:var(--fg);border-color:#cfd4e0}
.pill.on{background:var(--accent-soft);color:var(--accent);border-color:transparent;font-weight:600}
select.pill{color:var(--fg)}
.stats{margin-left:auto;font-size:12.5px;color:var(--dim)}
.list{display:grid;gap:12px}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:14px 16px;display:grid;gap:10px}
.card.resolved{opacity:.72}
.top{display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap}
.meta{display:flex;align-items:center;gap:6px;flex-wrap:wrap;font-size:12px;color:var(--dim)}
.badge{padding:2px 8px;border-radius:6px;font-size:11.5px;font-weight:600;background:#eef0f5;color:var(--fg)}
.badge.cat{background:var(--accent-soft);color:var(--accent)}
.badge.ok{background:var(--ok-soft);color:var(--ok)}
.badge.tag{font-weight:500;background:#f2f3f7;color:#4a4e5a}
.text{white-space:pre-wrap;word-break:break-word;font-size:13.5px;color:var(--fg)}
.imgs{display:flex;flex-wrap:wrap;gap:8px}
.imgs img{width:108px;height:108px;object-fit:cover;border-radius:8px;border:1px solid var(--line);cursor:zoom-in;background:#f0f1f5}
.foot{display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:8px;padding-top:6px;border-top:1px solid #f0f2f6;font-size:12px;color:var(--dim)}
.ops{display:flex;gap:8px}
.btn{border:1px solid var(--line);background:var(--card);color:var(--fg);padding:4px 10px;border-radius:7px;font-size:12px;cursor:pointer}
.btn:hover{background:#f3f5fa}
.btn.primary{background:var(--accent-soft);color:var(--accent);border-color:transparent;font-weight:600}
.pager{display:flex;align-items:center;gap:10px;margin-bottom:12px}.pager[hidden]{display:none}.pager button:disabled{opacity:.5;cursor:default}
.empty{text-align:center;color:var(--dim);padding:48px 0;background:var(--card);border:1px dashed var(--line);border-radius:12px}
.modal{position:fixed;inset:0;background:rgba(15,17,24,.78);display:none;align-items:center;justify-content:center;padding:20px;z-index:99}
.modal.open{display:flex}
.modal img{max-width:94vw;max-height:90vh;border-radius:10px;box-shadow:0 16px 48px rgba(0,0,0,.4)}
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div>
      <h1>pocketAI 反馈收件箱</h1>
      <p class="sub">仅你本人凭口令访问 · 不对外公开 · 原图私密存储</p>
    </div>
    <button class="btn" id="refresh">刷新</button>
  </header>
  <div class="toolbar">
    <button class="pill on" data-st="all">全部</button>
    <button class="pill" data-st="open">待处理</button>
    <button class="pill" data-st="resolved">已处理</button>
    <select class="pill" id="cat">
      <option value="all">全部分类</option>
      <option value="问题">问题</option>
      <option value="建议">建议</option>
      <option value="体验优化">体验优化</option>
      <option value="其他">其他</option>
    </select>
    <span class="stats" id="stats"></span>
  </div>
  <nav class="pager" hidden aria-label="反馈分页">
    <button class="btn" id="prev">上一页</button>
    <span id="page-info" aria-live="polite"></span>
    <button class="btn" id="next">下一页</button>
  </nav>
  <div class="list" id="list"></div>
</div>
<div class="modal" id="modal"><img id="modal-img" alt="screenshot"></div>
<script>
let allItems=[], stFilter="all", catFilter="all";
const pageSize=25, pager=document.querySelector(".pager"), prev=document.getElementById("prev"), next=document.getElementById("next");
let pageIndex=0;
prev.onclick=()=>{pageIndex--;render();};
next.onclick=()=>{pageIndex++;render();};
const timeFormat=new Intl.DateTimeFormat("zh-CN",{year:"numeric",month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",second:"2-digit",hour12:false});
const listEl=document.getElementById("list"), statsEl=document.getElementById("stats");
const modal=document.getElementById("modal"), modalImg=document.getElementById("modal-img");
modal.onclick=()=>modal.classList.remove("open");
document.addEventListener("keydown",e=>{if(e.key==="Escape")modal.classList.remove("open")});
function fmtTime(ts){if(!ts)return"-";const d=new Date(ts*1000);return Number.isFinite(d.getTime())?timeFormat.format(d):"-";}
function esc(s){return String(s).replace(/[&<>"']/g,m=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[m]));}
function render(){
  const openCnt=allItems.filter(x=>x.status!=="resolved").length;
  statsEl.textContent=`共 ${allItems.length} 条 · 待处理 ${openCnt} 条`;
  const rows=allItems.filter(x=>(stFilter==="all"||x.status===stFilter)&&(catFilter==="all"||x.category===catFilter));
  const pages=Math.ceil(rows.length/pageSize);
  pageIndex=Math.max(0,Math.min(pageIndex,pages-1));
  pager.hidden=pages<2;
  prev.disabled=pageIndex===0;
  next.disabled=pageIndex+1>=pages;
  document.getElementById("page-info").textContent=(pageIndex+1)+" / "+pages;
  if(!rows.length){listEl.innerHTML='<div class="empty">当前筛选条件下暂无反馈</div>';return;}
  listEl.innerHTML=rows.slice(pageIndex*pageSize,(pageIndex+1)*pageSize).map(x=>{
    const tags=(x.tags||[]).map(t=>`<span class="badge tag"># ${esc(t)}</span>`).join("");
    const imgs=(x.images||[]).map(f=>`<img src="img/${encodeURIComponent(f)}" loading="lazy" data-full="img/${encodeURIComponent(f)}" alt="附件截图">`).join("");
    const isRes=x.status==="resolved";
    return `<article class="card ${isRes?"resolved":""}">
      <div class="top">
        <div class="meta">
          <span class="badge">${esc(x.id)}</span>
          <span class="badge cat">${esc(x.category)}</span>
          ${isRes?'<span class="badge ok">已处理</span>':''}
          ${tags}
        </div>
        <span class="meta">${esc(fmtTime(x.time))} · ${esc(x.version||"")}</span>
      </div>
      <div class="text">${esc(x.text)}</div>
      ${imgs?`<div class="imgs">${imgs}</div>`:""}
      <div class="foot">
        <span>联系方式：${x.contact?esc(x.contact):"未填写"} · IP：${esc(x.ip||"-")}</span>
        <div class="ops">
          <button class="btn" data-copy="${esc(x.id)}">复制摘要</button>
          <button class="btn primary" data-toggle="${esc(x.id)}" data-next="${isRes?"open":"resolved"}">${isRes?"重新打开":"标记已处理"}</button>
        </div>
      </div>
    </article>`;
  }).join("");
  listEl.querySelectorAll("img[data-full]").forEach(img=>{
    img.onclick=()=>{modalImg.src=img.dataset.full;modal.classList.add("open");};
  });
  listEl.querySelectorAll("button[data-toggle]").forEach(btn=>{
    btn.onclick=async()=>{
      const id=btn.dataset.toggle, status=btn.dataset.next;
      btn.disabled=true;
      const r=await fetch("api/status",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({id,status})});
      if(r.ok){const it=allItems.find(x=>x.id===id);if(it)it.status=status;render();}else{btn.disabled=false;}
    };
  });
  listEl.querySelectorAll("button[data-copy]").forEach(btn=>{
    btn.onclick=async()=>{
      const it=allItems.find(x=>x.id===btn.dataset.copy);
      if(!it)return;
      const summary=`[${it.id}] (${it.category}${it.tags.length?" / "+it.tags.join(","):""}) ${it.version}\n${it.text}${it.contact?"\n联系: "+it.contact:""}`;
      try{await navigator.clipboard.writeText(summary);btn.textContent="已复制";setTimeout(()=>btn.textContent="复制摘要",1200);}catch{}
    };
  });
}
async function load(){
  const r=await fetch("api/items");
  if(!r.ok){listEl.innerHTML='<div class="empty">加载失败（HTTP '+r.status+'）</div>';return;}
  const data=await r.json();
  allItems=data.items||[];pageIndex=0;
  render();
}
document.querySelectorAll(".pill[data-st]").forEach(b=>b.onclick=()=>{
  document.querySelectorAll(".pill[data-st]").forEach(x=>x.classList.remove("on"));
  b.classList.add("on");stFilter=b.dataset.st;pageIndex=0;render();
});
document.getElementById("cat").onchange=e=>{catFilter=e.target.value;pageIndex=0;render();};
document.getElementById("refresh").onclick=load;
load();
</script>
</body>
</html>"""

ADMIN_HTML_BYTES = ADMIN_HTML.encode("utf-8")
ADMIN_HTML_GZIP = gzip.compress(ADMIN_HTML_BYTES, compresslevel=6)


class Handler(BaseHTTPRequestHandler):
    server_version = "ReflexFeedback/2.0"

    def setup(self):
        super().setup()
        self.connection.settimeout(READ_TIMEOUT_SECONDS)

    def _reply(self, code, body=b"", content_type="text/plain; charset=utf-8", extra_headers=None):
        self.send_response(code)
        if body:
            self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("X-Content-Type-Options", "nosniff")
        if extra_headers:
            for k, v in extra_headers.items():
                self.send_header(k, v)
        self.end_headers()
        if body:
            self.wfile.write(body)

    def _reply_json(self, code, obj):
        raw = json.dumps(obj, ensure_ascii=False).encode("utf-8")
        self._reply(code, raw, "application/json; charset=utf-8", {"Cache-Control": "no-store"})

    def _require_admin(self):
        if not ADMIN_PASSWORD:
            self._reply(503, b"Admin credentials not configured")
            return False
        auth = self.headers.get("Authorization", "")
        if not auth.startswith("Basic "):
            self._reply(
                401,
                b"Unauthorized",
                extra_headers={"WWW-Authenticate": 'Basic realm="pocketAI Feedback Admin"'},
            )
            return False
        try:
            decoded = base64.b64decode(auth[6:].strip()).decode("utf-8")
            user, pwd = decoded.split(":", 1)
        except Exception:
            self._reply(
                401,
                b"Unauthorized",
                extra_headers={"WWW-Authenticate": 'Basic realm="pocketAI Feedback Admin"'},
            )
            return False
        ok_user = hmac.compare_digest(user, ADMIN_USER)
        ok_pwd = hmac.compare_digest(pwd, ADMIN_PASSWORD)
        if not (ok_user and ok_pwd):
            self._reply(
                401,
                b"Unauthorized",
                extra_headers={"WWW-Authenticate": 'Basic realm="pocketAI Feedback Admin"'},
            )
            return False
        return True

    def _accepts_gzip(self):
        return "gzip" in (self.headers.get("Accept-Encoding") or "").lower()

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path in ("/admin", "/admin/"):
            if not self._require_admin():
                return
            if self._accepts_gzip():
                self._reply(
                    200,
                    ADMIN_HTML_GZIP,
                    "text/html; charset=utf-8",
                    {
                        "Cache-Control": "no-store",
                        "Content-Encoding": "gzip",
                        "Vary": "Accept-Encoding",
                    },
                )
            else:
                self._reply(
                    200,
                    ADMIN_HTML_BYTES,
                    "text/html; charset=utf-8",
                    {"Cache-Control": "no-store", "Vary": "Accept-Encoding"},
                )
            return
        if path == "/admin/api/items":
            if not self._require_admin():
                return
            with LOCK:
                _, raw_json, gz_json = _items_cache_entry()
            if gz_json is not None and self._accepts_gzip():
                self._reply(
                    200,
                    gz_json,
                    "application/json; charset=utf-8",
                    {
                        "Cache-Control": "no-store",
                        "Content-Encoding": "gzip",
                        "Vary": "Accept-Encoding",
                    },
                )
            else:
                self._reply(
                    200,
                    raw_json,
                    "application/json; charset=utf-8",
                    {"Cache-Control": "no-store", "Vary": "Accept-Encoding"},
                )
            return
        if path.startswith("/admin/img/"):
            if not self._require_admin():
                return
            fname = path[len("/admin/img/") :]
            if not IMG_NAME_RE.fullmatch(fname):
                self._reply(400)
                return
            fpath = os.path.join(UPLOAD_DIR, fname)
            if not os.path.isfile(fpath):
                self._reply(404)
                return
            ext = fname.rsplit(".", 1)[-1]
            try:
                with open(fpath, "rb") as fh:
                    raw = fh.read()
            except OSError:
                self._reply(503)
                return
            self._reply(
                200,
                raw,
                EXT_MIME.get(ext, "application/octet-stream"),
                {
                    "Cache-Control": "private, max-age=3600",
                    "Content-Security-Policy": "default-src 'none'",
                },
            )
            return
        self._reply(404)

    def do_POST(self):
        path = self.path.split("?", 1)[0]
        if path == "/admin/api/status":
            if not self._require_admin():
                return
            self._handle_admin_status()
            return
        if path != "/feedback":
            self._reply(404)
            return
        self._handle_submit_feedback()

    def _handle_admin_status(self):
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            self._reply(400)
            return
        if length <= 0 or length > 4096:
            self._reply(400)
            return
        try:
            raw = self.rfile.read(length)
            data = json.loads(raw.decode("utf-8"))
            item_id = data.get("id")
            status = data.get("status")
            if not isinstance(item_id, str) or not ID_RE.fullmatch(item_id):
                self._reply(400)
                return
            if status not in ("open", "resolved"):
                self._reply(400)
                return
        except Exception:
            self._reply(400)
            return
        with LOCK:
            mapping = load_status_map()
            try:
                if mapping.get(item_id) != status:
                    mapping[item_id] = status
                    save_status_map(mapping)
            except OSError:
                self._reply(503)
                return
        self._reply_json(200, {"ok": True, "id": item_id, "status": status})

    def _handle_submit_feedback(self):
        peer = self.client_address[0] if self.client_address else ""
        forwarded = self.headers.get("X-Real-IP")
        ip = logged_ip(peer, forwarded)
        key = rate_key(peer, forwarded)
        now = time.time()

        limited = False
        with LOCK:
            stale = [item for item, hits in RECENT.items() if not _fresh(hits, now)]
            for item in stale:
                del RECENT[item]
            hits = _fresh(RECENT.get(key, []), now)
            if key not in RECENT and len(RECENT) >= MAX_RECENT_KEYS:
                limited = True
            elif len(hits) >= LIMIT_PER_WINDOW:
                RECENT[key] = hits
                limited = True
        if limited:
            try:
                length = int(self.headers.get("Content-Length", "0"))
                if 0 < length <= 65536:
                    self.rfile.read(length)
            except (ValueError, OSError):
                pass
            self._reply(429)
            return

        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            self._reply(400)
            return
        if length <= 0 or length > MAX_BYTES:
            self._reply(413 if length > MAX_BYTES else 400)
            return

        try:
            raw = self.rfile.read(length)
            if len(raw) < length:
                raise ValueError("truncated body")
            data = json.loads(raw.decode("utf-8"))
            if not isinstance(data, dict):
                raise ValueError("object required")

            raw_tags = data.get("tags")
            tags = []
            if isinstance(raw_tags, list):
                for item in raw_tags:
                    if isinstance(item, str):
                        t = item.strip()[:24]
                        if t and t not in tags:
                            tags.append(t)
                    if len(tags) >= 6:
                        break

            text_val = data.get("text")
            text = text_val.strip() if isinstance(text_val, str) else ""
            if not text and tags:
                text = "【快速反馈】" + "、".join(tags)
            if not text:
                raise ValueError("empty text")

            decoded_images = []
            raw_images = data.get("images")
            if raw_images is not None:
                if not isinstance(raw_images, list) or len(raw_images) > MAX_IMAGE_COUNT:
                    raise ValueError("too many images")
                for img in raw_images:
                    if not isinstance(img, dict):
                        raise ValueError("invalid image item")
                    b64 = img.get("data")
                    if not isinstance(b64, str) or not b64:
                        raise ValueError("empty image data")
                    if "," in b64 and b64.startswith("data:"):
                        b64 = b64.split(",", 1)[1]
                    img_bytes = base64.b64decode(b64, validate=True)
                    if len(img_bytes) == 0 or len(img_bytes) > MAX_IMAGE_BYTES:
                        self._reply(413)
                        return
                    ext = detect_image_ext(img_bytes)
                    if ext is None:
                        raise ValueError("unsupported image magic")
                    decoded_images.append((ext, img_bytes))

            fb_id = f"FB-{time.strftime('%Y%m%d', time.localtime(now))}-{secrets.token_hex(3).upper()}"
            raw_version = data.get("version")
            entry = {
                "id": fb_id,
                "time": int(now),
                "ip": ip,
                "version": ("" if raw_version is None else str(raw_version))[:32],
                "text": text[:1000],
            }
            app_name = data.get("app")
            if isinstance(app_name, str) and app_name.strip():
                entry["app"] = app_name.strip()[:32]
            category = data.get("category")
            if isinstance(category, str) and category.strip():
                entry["category"] = category.strip()[:16]
            if tags:
                entry["tags"] = tags
            contact = data.get("contact")
            if isinstance(contact, str) and contact.strip():
                entry["contact"] = contact.strip()[:100]
        except (TimeoutError, socket.timeout):
            self._reply(408)
            return
        except Exception:
            self._reply(400)
            return

        saved_files = []
        with LOCK:
            now_commit = time.time()
            hits = _fresh(RECENT.get(key, []), now_commit)
            if (key not in RECENT and len(RECENT) >= MAX_RECENT_KEYS) or len(hits) >= LIMIT_PER_WINDOW:
                if key in RECENT:
                    RECENT[key] = hits
                self._reply(429)
                return

            try:
                store_size = os.path.getsize(STORE)
            except OSError:
                store_size = 0

            incoming_img_bytes = sum(len(b) for _, b in decoded_images)
            if incoming_img_bytes > 0:
                if dir_size_bytes(UPLOAD_DIR) + incoming_img_bytes > MAX_UPLOAD_DIR_BYTES:
                    self._reply(507)
                    return

            img_names = []
            try:
                if decoded_images:
                    os.makedirs(UPLOAD_DIR, mode=0o700, exist_ok=True)
                    for idx, (ext, img_bytes) in enumerate(decoded_images, start=1):
                        fname = f"{fb_id}_{idx}.{ext}"
                        fpath = os.path.join(UPLOAD_DIR, fname)
                        fd = os.open(fpath, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0), 0o600)
                        with os.fdopen(fd, "wb") as fh:
                            fh.write(img_bytes)
                        saved_files.append(fpath)
                        img_names.append(fname)
                    entry["images"] = img_names

                record = (json.dumps(entry, ensure_ascii=False) + "\n").encode("utf-8")
                if store_size + len(record) > MAX_STORE_BYTES:
                    for fp in saved_files:
                        try:
                            os.remove(fp)
                        except OSError:
                            pass
                    self._reply(507)
                    return

                store_parent = os.path.dirname(STORE) or "."
                os.makedirs(store_parent, exist_ok=True)
                with open(STORE, "ab") as fh:
                    fh.write(record)
                if incoming_img_bytes > 0:
                    _record_upload_delta(UPLOAD_DIR, incoming_img_bytes)
                _invalidate_items_cache()
            except OSError:
                for fp in saved_files:
                    try:
                        os.remove(fp)
                    except OSError:
                        pass
                _UPLOAD_CACHE["mtime_ns"] = None
                self._reply(503)
                return

            hits.append(now_commit)
            RECENT[key] = hits

        self._reply_json(201, {"ok": True, "id": fb_id, "saved_images": len(img_names)})

    def log_message(self, *args):
        pass


if __name__ == "__main__":
    server = ThreadingHTTPServer(("127.0.0.1", 8787), Handler)
    server.daemon_threads = True
    server.serve_forever()
