"""Windows only. Runs the local.pocketbench build on a private non-input desktop. No SendKeys."""

import http.client
import json
import os
from pathlib import Path
import socket
import statistics
import sys
import tempfile
import threading
import time
import uuid

import psutil
import pywintypes
import win32api
import win32con as wc
import win32gui as gui
import win32job as jobs
import win32process as wp
import win32service as ws
from playwright.sync_api import sync_playwright


BENCH_DIR = (
    Path(os.environ.get("CARGO_TARGET_DIR") or "src-tauri/target") / "bench.local"
)


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait(fn, timeout=15):
    start = time.perf_counter()
    while time.perf_counter() - start < timeout:
        result = fn()
        if result:
            return result
        time.sleep(0.005)
    raise TimeoutError(fn.__name__)


def summary(values):
    return [
        round(statistics.median(values), 3),
        round(sorted(values)[int(0.95 * len(values) - 0.001)], 3),
    ]


def health_probe(bridge, repeats):
    for size in (0, 30000):
        samples, connects, transfers = [], [], []
        for _ in range(repeats):
            conn = http.client.HTTPConnection("127.0.0.1", bridge, timeout=2)
            t = time.perf_counter()
            try:
                conn.connect()
                connected = time.perf_counter()
                conn.request(
                    "GET", "/v1/bridge/health", headers={"X-Local-Probe": "a" * size}
                )
                resp = conn.getresponse()
                assert (
                    resp.status == 200 and json.loads(resp.read())["app"] == "pocketAI"
                )
                done = time.perf_counter()
                samples.append(1000 * (done - t))
                connects.append(1000 * (connected - t))
                transfers.append(1000 * (done - connected))
            except Exception:
                print("failed after", size, len(samples), "successes", flush=True)
                raise
            finally:
                conn.close()
        print(
            "connect/transfer", size, summary(connects), summary(transfers), flush=True
        )
        print(
            "health",
            size,
            summary(samples),
            round(1000 * len(samples) / sum(samples), 1),
            flush=True,
        )


def run(pw, root, exe, full, background):
    name = "PocketCPU" + uuid.uuid4().hex
    desktop = ws.CreateDesktop(name, 0, 0x1FF, None)
    job = jobs.CreateJobObject(None, name)
    limits = jobs.QueryInformationJobObject(job, jobs.JobObjectExtendedLimitInformation)
    limits["BasicLimitInformation"][
        "LimitFlags"
    ] |= jobs.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    jobs.SetInformationJobObject(job, jobs.JobObjectExtendedLimitInformation, limits)
    si = wp.STARTUPINFO()
    si.lpDesktop = name
    debug, bridge = port(), port()
    assert debug != bridge
    (root / "settings.json").write_text(
        json.dumps(
            dict(
                theme="light",
                hotkey="Ctrl+Shift+F11",
                capture_hotkey="Ctrl+Shift+F12",
                auto_check_updates=False,
                selection_popup_enabled=full,
                floating_orb_enabled=False,
            )
        ),
        encoding="utf8",
    )
    (root / "bridge.json").write_text(json.dumps(dict(port=bridge)), encoding="utf8")
    env = dict(
        os.environ,
        CUDA_VISIBLE_DEVICES="-1",
        POCKETAI_CONFIG_DIR=str(root),
        WEBVIEW2_USER_DATA_FOLDER=str(root / "wv"),
        LOCALAPPDATA=str(root),
        APPDATA=str(root),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--disable-gpu --disable-gpu-compositing --disable-background-networking --disable-quic --proxy-server=http://127.0.0.1:9 --proxy-bypass-list=tauri.localhost --remote-debugging-port={debug}",
    )
    start = time.perf_counter()
    process, thread, pid, _ = wp.CreateProcess(
        str(exe),
        f'"{exe}" --background' if background else None,
        None,
        None,
        False,
        wc.CREATE_SUSPENDED,
        env,
        str(root),
        si,
    )
    try:
        proc = psutil.Process(pid)
        assert proc.ppid() == os.getpid() and Path(proc.exe()).samefile(exe)
        try:
            jobs.AssignProcessToJobObject(job, process)
        except Exception:
            win32api.TerminateProcess(process, 1)
            raise
        wp.ResumeThread(thread)
        if "--audit" in sys.argv:
            # Bound a native deadlock even when the renderer cannot answer CDP.
            def timeout_audit():
                if wp.GetExitCodeProcess(process) == 259:
                    print("private desktop watchdog expired", flush=True)
                    win32api.TerminateProcess(process, 1)

            watchdog = threading.Timer(20, timeout_audit)
            watchdog.start()

        def find(cls=None, title=None):
            if not proc.is_running() or wp.GetExitCodeProcess(process) != 259:
                raise RuntimeError(("app exited", wp.GetExitCodeProcess(process)))
            try:
                handles = desktop.EnumDesktopWindows()
            except pywintypes.error:
                return None
            for h in handles:
                if (
                    wp.GetWindowThreadProcessId(h)[1] == pid
                    and (not cls or gui.GetClassName(h) == cls)
                    and (not title or gui.GetWindowText(h) == title)
                ):
                    return h

        hwnd = wait(lambda: find(title="pocketAI"))
        native = time.perf_counter() - start

        def listening():
            return any(
                c.laddr.port == debug and c.status == "LISTEN"
                for child in proc.children(recursive=True)
                if child.name().lower() == "msedgewebview2.exe"
                for c in child.net_connections("tcp")
            )

        wait(listening)
        browser = pw.chromium.connect_over_cdp(
            f"http://127.0.0.1:{debug}", timeout=7000
        )
        session = browser.new_browser_cdp_session()
        for _ in range(50):
            pages = [p for c in browser.contexts for p in c.pages]
            page = next((p for p in pages if "://tauri.localhost" in p.url), None)
            if page:
                break
            session.send("Target.getTargets")
            time.sleep(0.1)
        if not page:
            from urllib.parse import urlparse

            print(
                [(urlparse(p.url).hostname, p.is_closed()) for p in pages], flush=True
            )
            raise RuntimeError("no local renderer")
        page.wait_for_selector(
            '#seg [aria-current="true"]', state="attached", timeout=6000
        )
        print(
            "background" if background else "foreground",
            "startup native/ui ms",
            round(native * 1000, 2),
            round((time.perf_counter() - start) * 1000, 2),
            flush=True,
        )

        def footprint(tag):
            procs = [proc] + proc.children(recursive=True)
            info = [p.memory_info() for p in procs if p.is_running()]
            print(
                tag,
                len(info),
                sum(m.rss for m in info),
                sum(m.private for m in info),
                flush=True,
            )

        time.sleep(0.7)
        footprint("background" if background else "one")
        if "--audit" in sys.argv:
            key = wait(lambda: find(cls="global_hotkey_app"))
            key_id = json.loads(
                (BENCH_DIR / "scripts.json").read_text(encoding="utf8")
            )["hotkey"]

            def wake():
                gui.PostMessage(key, wc.WM_HOTKEY, key_id, (wc.VK_F11 << 16) | 6)
                wait(lambda: gui.IsWindowVisible(hwnd))

            def settings():
                return json.loads((root / "settings.json").read_text(encoding="utf8"))

            def resize():
                x, y, r, b = gui.GetWindowRect(hwnd)
                gui.SetWindowPos(
                    hwnd,
                    0,
                    x + 8,
                    y + 5,
                    r - x + 44,
                    b - y + 28,
                    wc.SWP_NOACTIVATE | wc.SWP_NOZORDER,
                )
                time.sleep(0.06)

            if background:
                assert not gui.IsWindowVisible(hwnd)
                probe = json.loads(
                    (BENCH_DIR / "scripts.json").read_text(encoding="utf8")
                )
                origin = page.evaluate("location.origin")
                if origin in probe:
                    # Real hidden WebView2, local fixture only. Do not change the
                    # document visibility API or allow any provider navigation.
                    page.evaluate(
                        """()=>{const n=document.createElement('div');
                      n.id='answer-fixture';n.className='ds-markdown';n.style.display='contents';
                      n.textContent='hidden-window answer';document.body.append(n)}"""
                    )
                    try:
                        result = json.loads(page.evaluate(probe[origin]))
                        assert result[
                            "text"
                        ] == "hidden-window answer" and not gui.IsWindowVisible(hwnd)
                        print("hidden WebView2 extraction OK", flush=True)
                    finally:
                        page.evaluate(
                            "document.querySelector('#answer-fixture').remove()"
                        )
                elif "--check" in sys.argv:
                    raise AssertionError("missing hidden-window fixture")
                gui.PostMessage(key, wc.WM_HOTKEY, key_id, (wc.VK_F11 << 16) | 6)
                results = page.evaluate(
                    """async()=>{
                  const invoke=window.__TAURI_INTERNALS__.invoke;
                  const ids=['deepseek','doubao','doubao','kimi','qianwen','kimi','deepseek','doubao'];
                  const work=ids.map(id=>invoke('set_client',{id}));
                  const responses=await Promise.allSettled(work);
                  const fail=responses.filter(v=>v.status==='rejected').length;
                  await invoke('set_client',{id:'kimi'});
                  const logins=await Promise.allSettled(Array.from({length:5},()=>invoke('open_predict_window',{client:'kimi'})));
                  return [fail,logins.filter(v=>v.status==='rejected').length,(await invoke('get_settings')).client];
                }"""
                )
                time.sleep(0.55)
                active = page.evaluate(
                    "document.querySelector('#seg [aria-current=true]')?.dataset.id"
                )
                count = len(session.send("Target.getTargets")["targetInfos"])
                print(
                    "client race",
                    results,
                    "selected",
                    active,
                    "targets",
                    count,
                    flush=True,
                )
                assert results == [0, 0, "kimi"] and active == "kimi" and count == 6
                assert settings()["client"] == "kimi"

                # Error documents on offline providers all report "visible"
                # in CDP. Read the real child HWND visibility instead.
                def child_views():
                    result = set()

                    def inspect(child, _):
                        if gui.GetClassName(
                            child
                        ) == "WRY_WEBVIEW" and gui.IsWindowVisible(child):
                            result.add(child)
                        return True

                    gui.EnumChildWindows(hwnd, inspect, None)
                    return result

                kimi = child_views()
                assert len(kimi) == 2
                page.evaluate(
                    "window.__TAURI_INTERNALS__.invoke('set_client',{id:'doubao'})"
                )
                doubao = child_views()
                assert len(doubao) == 2 and len(kimi & doubao) == 1
                page.evaluate(
                    "window.__TAURI_INTERNALS__.invoke('set_client',{id:'kimi'})"
                )
                assert child_views() == kimi
                # A detached sibling must not intercept tab changes, even
                # after several requests for the same independent session.
                sidecar = page.evaluate(
                    """async()=>{
                  const call=window.__TAURI_INTERNALS__.invoke;
                  const attempts=await Promise.allSettled(Array.from({length:3},()=>call('reset_sidecar_session')));
                  return attempts.filter(v=>v.status==='rejected').length
                }"""
                )
                assert sidecar == 0
                time.sleep(0.35)
                assert len(session.send("Target.getTargets")["targetInfos"]) == 7
                side = child_views()
                assert len(side) == 2 and len(side & kimi) == 1 and side != doubao
                page.evaluate("window.__TAURI_INTERNALS__.invoke('exit_sidecar_mode')")
                assert child_views() == kimi
                print("native UI + one active child, sidecar reuse OK", flush=True)
                # A late switch must not reopen a just-hidden parent.
                gui.PostMessage(hwnd, wc.WM_CLOSE, 0, 0)
                wait(lambda: not gui.IsWindowVisible(hwnd))
                page.evaluate(
                    "window.__TAURI_INTERNALS__.invoke('set_client',{id:'doubao'})"
                )
                assert not gui.IsWindowVisible(hwnd)
                wake()
                wait(lambda: settings()["client"] == "doubao")
                page.wait_for_function(
                    "document.querySelector('#seg [aria-current=true]')?.dataset.id==='doubao'",
                    timeout=2000,
                )
                assert child_views() == doubao
                print("hidden switch and wake OK", flush=True)
                return
            page.evaluate(
                "window.__TAURI_INTERNALS__.invoke('set_window_mode',{mode:'compact'})"
            )
            time.sleep(0.8)
            initial = settings()["bounds"]
            # Resize away and back so applying compact leaves the current size
            # unchanged. A later move must not revive the old resize intent.
            pos = gui.GetWindowRect(hwnd)
            resize()
            x, y, r, b = pos
            flags = wc.SWP_NOACTIVATE | wc.SWP_NOZORDER
            gui.SetWindowPos(hwnd, 0, x, y, r - x, b - y, flags)
            time.sleep(0.05)
            page.evaluate(
                "window.__TAURI_INTERNALS__.invoke('set_window_mode',{mode:'compact'})"
            )
            time.sleep(0.29)
            gui.SetWindowPos(hwnd, 0, x + 4, y, r - x, b - y, flags | wc.SWP_NOSIZE)
            time.sleep(0.55)
            preset = settings()["window_mode"]
            print("reselected preset", preset, flush=True)
            page.evaluate(
                "window.__TAURI_INTERNALS__.invoke('set_window_mode',{mode:'compact'})"
            )
            time.sleep(0.8)
            resize()
            gui.PostMessage(hwnd, wc.WM_CLOSE, 0, 0)
            wait(lambda: not gui.IsWindowVisible(hwnd))
            time.sleep(0.65)
            first = settings()
            hidden_ok = (
                first["window_mode"] == "custom"
                and first["bounds"]["width"] > initial["width"]
            )
            print(
                "quick hide",
                hidden_ok,
                initial["width"],
                first["bounds"]["width"],
                flush=True,
            )
            wake()
            time.sleep(0.7)
            resize()
            page.evaluate(
                "()=>{setTimeout(()=>window.__TAURI_INTERNALS__.invoke('app_quit'),20)}"
            )
            wait(lambda: wp.GetExitCodeProcess(process) != 259)
            last = settings()
            exit_ok = last["bounds"]["width"] > first["bounds"]["width"]
            print("quick exit", exit_ok, last["bounds"]["width"], flush=True)
            assert (
                preset == "compact"
                and hidden_ok
                and exit_ok
                and wp.GetExitCodeProcess(process) == 0
            )
            return
        if background:
            assert not gui.IsWindowVisible(hwnd)
            initial_views = len(session.send("Target.getTargets")["targetInfos"])
            print("background views", initial_views, flush=True)
            key = wait(lambda: find(cls="global_hotkey_app"))
            key_id = json.loads(
                (BENCH_DIR / "scripts.json").read_text(encoding="utf8")
            )["hotkey"]
            t = time.perf_counter()
            gui.PostMessage(key, wc.WM_HOTKEY, key_id, (wc.VK_F11 << 16) | 6)
            wait(lambda: gui.IsWindowVisible(hwnd))
            print(
                "first wake ms", round(1000 * (time.perf_counter() - t), 2), flush=True
            )
            time.sleep(0.9)
            views = len(session.send("Target.getTargets")["targetInfos"])
            print("after wake targets", views, flush=True)
            if "--check" in sys.argv:
                assert initial_views == 1 and views == 2
            return
        if "--bridge-only" in sys.argv:
            assert any(
                c.laddr.port == bridge and c.status == "LISTEN"
                for c in proc.net_connections("tcp")
            )
            health_probe(bridge, 500)
            return
        if not full:
            return
        assert gui.IsWindowVisible(hwnd)
        assert page.evaluate(
            "document.querySelector('#seg').offsetWidth>0 && document.querySelector('#bar').offsetHeight>0"
        )
        print(
            "ui",
            page.evaluate(
                "Array.from(document.querySelectorAll('#seg button'),n=>n.textContent)"
            ),
        )

        def validate(view, tag):
            view.wait_for_selector(".win-resize", state="attached", timeout=5000)
            assert view.locator(".win-resize").count() == 8
            assert view.evaluate(
                "document.documentElement.dataset.winFrame==='true' && document.body.offsetWidth>0"
            )
            assert view.evaluate("document.documentElement.scrollWidth<=innerWidth+1")
            view.screenshot(path=str(exe.parent / (tag + ".png")), timeout=5000)

        validate(page, "bar")
        for i in range(2):
            page.evaluate("window.__TAURI_INTERNALS__.invoke('win_toggle_maximize')")
            page.wait_for_function(
                "v=>(document.documentElement.dataset.maximized==='true')===v",
                arg=i == 0,
                timeout=4000,
            )
        print("frame ok", flush=True)
        assert any(
            c.laddr.port == bridge and c.status == "LISTEN"
            for c in proc.net_connections("tcp")
        )
        page.evaluate(
            "window.__TAURI_INTERNALS__.invoke('set_window_mode',{mode:'compact'})"
        )
        time.sleep(0.8)
        x, y, r, b = gui.GetWindowRect(hwnd)
        flags = wc.SWP_NOACTIVATE | wc.SWP_NOZORDER
        gui.SetWindowPos(hwnd, 0, x, y, r - x + 35, b - y + 18, flags)
        for i in range(160):
            gui.SetWindowPos(hwnd, 0, x + i % 10 + 1, y, r - x + 35, b - y + 18, flags)
        time.sleep(0.9)
        saved_mode = json.loads((root / "settings.json").read_text(encoding="utf8"))[
            "window_mode"
        ]
        print("resize then move", saved_mode, flush=True)
        if "--wake-only" not in sys.argv:
            health_probe(bridge, 80)
        for client in ["doubao", "qianwen", "kimi", "deepseek"]:
            page.evaluate(
                "id=>document.querySelector('[data-id='+id+']').click()", client
            )
            wait(
                lambda: json.loads(
                    (root / "settings.json").read_text(encoding="utf8")
                ).get("client")
                == client
            )
        time.sleep(1)
        footprint("four")
        key = wait(lambda: find(cls="global_hotkey_app"))
        key_id = json.loads((BENCH_DIR / "scripts.json").read_text(encoding="utf8"))[
            "hotkey"
        ]
        show, hide = [], []
        for _ in range(40 if "--wake-only" in sys.argv else 20):
            for mode, values in ((False, hide), (True, show)):
                t = time.perf_counter()
                if not mode:
                    gui.PostMessage(hwnd, wc.WM_CLOSE, 0, 0)
                else:
                    gui.PostMessage(key, wc.WM_HOTKEY, key_id, (wc.VK_F11 << 16) | 6)
                while bool(gui.IsWindowVisible(hwnd)) != mode:
                    if time.perf_counter() - t > 2:
                        raise TimeoutError(("visibility", mode))
                    time.sleep(0)
                values.append(1000 * (time.perf_counter() - t))
                time.sleep(0.075)
        print("WM_CLOSE/WM_HOTKEY ms", summary(hide), summary(show), flush=True)
        if "--wake-only" in sys.argv:
            assert summary(show)[1] < 50 and summary(hide)[1] < 50
            return
        gui.PostMessage(hwnd, wc.WM_CLOSE, 0, 0)
        wait(lambda: not gui.IsWindowVisible(hwnd))
        time.sleep(32)
        footprint("hidden")

        def usage():
            cpu = switches = 0
            for p in [proc] + proc.children(recursive=True):
                try:
                    t = p.cpu_times()
                    cpu += t.user + t.system
                    switches += p.num_ctx_switches().voluntary
                except psutil.NoSuchProcess:
                    continue
            return cpu, switches

        a = usage()
        time.sleep(5)
        b = usage()
        print("idle 5s cpu/context switches", round(b[0] - a[0], 4), b[1] - a[1])
        gui.PostMessage(key, wc.WM_HOTKEY, key_id, (wc.VK_F11 << 16) | 6)
        wait(lambda: gui.IsWindowVisible(hwnd))

        def open_view(view, selector, tag):
            view.evaluate("s=>document.querySelector(s).click()", selector)

            def lookup():
                session.send("Target.getTargets")
                return next(
                    (
                        p
                        for c in browser.contexts
                        for p in c.pages
                        if p.url.endswith("/" + tag + ".html")
                    ),
                    None,
                )

            other = wait(lookup)
            validate(other, tag)
            return other

        settings = open_view(page, "#settings", "settings")
        feedback = open_view(settings, "#open-feedback-top", "feedback")
        images = feedback.evaluate(
            """async()=>{
          const canvas=document.createElement('canvas');
          canvas.width=1024;canvas.height=640;
          const ctx=canvas.getContext('2d'),raw=ctx.createImageData(1024,640);
          for(let i=0;i<raw.data.length;i++) raw.data[i]=i%4===3?255:((i*2654435761)>>>19)%256;
          ctx.putImageData(raw,0,0);
          const blob=await new Promise(resolve=>canvas.toBlob(resolve,'image/png'));
          const input=document.querySelector('#fb-files'),send=document.querySelector('#send');
          const text=document.querySelector('textarea');
          text.value='local fixture';text.dispatchEvent(new Event('input'));
          const t=performance.now();
          for(let i=0;i<5;i++){
            const dt=new DataTransfer();
            dt.items.add(new File([blob],i+'.png',{type:'image/png'}));
            input.files=dt.files;input.dispatchEvent(new Event('change'));
          }
          const locked=send.disabled;
          let lag=0,last=t;
          const count=()=>document.querySelectorAll('#thumb-strip img').length;
          while(count()<3 || send.disabled || performance.now()-t<1200){
            await new Promise(r=>setTimeout(r,10));
            const now=performance.now();lag=Math.max(lag,now-last);last=now;
            if(now-t>10000) throw Error('images timeout');
          }
          return {count:count(),locked,lag};
        }"""
        )
        print("attachment burst", images, flush=True)
        if "--check" in sys.argv:
            feedback.evaluate(
                """()=>{
                document.querySelector('.thumb-del').click();
                const input=document.querySelector('#fb-files'),dt=new DataTransfer();
                dt.items.add(new File(['broken'],'bad.png',{type:'image/png'}));
                input.files=dt.files;input.dispatchEvent(new Event('change'));
            }"""
            )
            feedback.wait_for_function(
                "!document.querySelector('#send').disabled && document.querySelectorAll('.thumb-item').length===2 && document.querySelector('#status-text').classList.contains('err')"
            )
        for view in (feedback, settings):
            view.evaluate("document.querySelector('#close').click()")
        print("companion windows ok", flush=True)
        quick = next(
            p
            for c in browser.contexts
            for p in c.pages
            if p.url.endswith("/quickbar.html")
        )
        quick.add_script_tag(
            content=(BENCH_DIR.parent / "card.local").read_text(encoding="utf8")
        )
        probe = quick.evaluate("runCardProbe()")
        print(
            "card 80-95 turns ms", summary(probe["times"]), probe["stable"], flush=True
        )
        burst = page.evaluate(
            """async()=>{
          const invoke=window.__TAURI_INTERNALS__.invoke;
          const samples=[];
          for(let batch=0; batch<9; batch++){
            const t=performance.now();
            await Promise.all(Array.from({length:100},(_,i)=>invoke('set_focus_on_open',{enabled:i%2===1})));
            samples.push(performance.now()-t);
          }
          await invoke('set_focus_on_open',{enabled:false});
          return samples;
        }"""
        )
        print("100 settings IPC ms", summary(burst), flush=True)
        page.evaluate(
            "()=>{setTimeout(()=>window.__TAURI_INTERNALS__.invoke('app_quit'),25)}"
        )
        wait(lambda: wp.GetExitCodeProcess(process) != 259)
        assert wp.GetExitCodeProcess(process) == 0
        persisted = json.loads((root / "settings.json").read_text(encoding="utf8"))
        assert persisted["focus_on_open"] is False and persisted["client"] == "deepseek"
        print("graceful exit persisted", flush=True)
        if "--check" in sys.argv:
            assert summary(burst)[0] < 120, burst
            assert summary(show)[1] < 50 and summary(hide)[1] < 50
            assert images["count"] == 3 and images["locked"] and images["lag"] < 250
            assert saved_mode == "custom", saved_mode
            assert probe["stable"] and summary(probe["times"])[0] < 30
    finally:
        if "--audit" in sys.argv and "watchdog" in locals():
            watchdog.cancel()
            watchdog.join()
        win32api.CloseHandle(job)
        thread.Close()
        process.Close()
        time.sleep(0.8)
        desktop.CloseDesktop()


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    if b"local.pocketbench.cpu20261231" not in exe.read_bytes():
        raise SystemExit(
            "Use dedicated --config identifier, never run an installed binary"
        )
    with sync_playwright() as pw:
        for i in range(
            0 if "--bridge-only" in sys.argv or "--wake-only" in sys.argv else -1,
            int(sys.argv[2]),
        ):
            with tempfile.TemporaryDirectory(dir=exe.parent) as directory:
                if "--audit" in sys.argv:
                    if (
                        i < 0
                        and "--geometry" in sys.argv
                        or i >= 0
                        and "--race" in sys.argv
                    ):
                        continue
                run(pw, Path(directory), exe, i == 0, i < 0)
