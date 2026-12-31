"""Runs the actual generated client scripts on a local synthetic DOM, without contacting providers."""

import json
import os
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright
import math
import statistics


def stats(values):
    return [
        round(statistics.median(values), 3),
        round(sorted(values)[math.ceil(0.95 * len(values)) - 1], 3),
    ]


BENCH_DIR = (
    Path(os.environ.get("CARGO_TARGET_DIR") or "src-tauri/target") / "bench.local"
)

scripts = json.loads((BENCH_DIR / "scripts.json").read_text(encoding="utf8"))


def adversarial(browser):
    failures = []

    def check(label, value):
        if not value:
            failures.append(label)

    page = browser.new_page()
    for kind in ("image", "file", "paste", "drop", "compositionstart", "keydown"):
        editor = (
            '<div contenteditable="true" style="width:300px;height:80px"></div>'
            if kind == "image"
            else "<textarea></textarea>"
        )
        page.set_content(
            "<form>" + editor + "<input type=file><input type=file></form>"
        )
        if kind not in ("image", "file"):
            page.evaluate(
                "type=>document.querySelector('textarea').addEventListener(type,e=>e.stopImmediatePropagation())",
                kind,
            )
        assert page.evaluate(scripts["insert"]) == "filled"
        check(
            "weak reference",
            page.evaluate("window.__pocketDraft.element instanceof WeakRef"),
        )
        if kind == "image":
            page.evaluate(
                "document.querySelector('div').append(document.createElement('img'))"
            )
        elif kind == "file":
            page.locator("input").last.set_input_files(
                {"name": "doc.pdf", "mimeType": "application/pdf", "buffer": b"fixture"}
            )
        else:
            page.evaluate(
                """kind=>{
              const editor=document.querySelector('textarea');
              editor.dispatchEvent(kind==='keydown'?new KeyboardEvent(kind,{key:'Enter'}):new Event(kind));
            }""",
                kind,
            )
        check(kind + " draft", page.evaluate(scripts["replace"]) == "draft")
        if kind == "image":
            check("image survives", page.locator("img").count() == 1)
        if kind == "file":
            check(
                "file survives",
                page.locator("input").last.evaluate("x=>x.files.length===1"),
            )
    page.set_content("<textarea></textarea>")
    assert page.evaluate(scripts["insert"]) == "filled"
    assert page.evaluate(scripts["insert"]) == "filled"
    if "prefix" in scripts:
        assert page.evaluate(scripts["prefix"]) == "filled"
        check(
            "prefix weak reference",
            page.evaluate("window.__pocketPrefix.element instanceof WeakRef"),
        )
    # Remove the editor in a live page. A strong listener closure would keep
    # the detached node alive even if marker.element itself were a WeakRef.
    page.set_content("<textarea></textarea>")
    assert page.evaluate(scripts["insert"]) == "filled"
    page.evaluate("document.body.replaceChildren()")
    cdp = page.context.new_cdp_session(page)
    cdp.send("HeapProfiler.collectGarbage")
    cdp.detach()
    check(
        "detached editor collected",
        page.evaluate("!window.__pocketDraft?.element?.deref?.()"),
    )
    cases = [
        (
            "hidden last",
            '<div class="ds-markdown">real</div><div class="markdown-preview" style="display:none">old</div>',
            1,
            "real",
        ),
        (
            "ancestors",
            '<p class="ds-markdown">A</p>'
            + "".join(
                "<div " + attr + '><span class="markdown">bad</span></div>'
                for attr in (
                    "hidden",
                    'aria-hidden="true"',
                    'style="visibility:hidden"',
                    'style="display:none"',
                )
            ),
            1,
            "A",
        ),
        (
            "multi-turn",
            '<section class="chat-message-content-list">'
            + "".join(
                f'<div class="user-message">Q{i}</div><div class="ds-markdown">A{i}</div>'
                for i in range(2)
            )
            + "</section>",
            2,
            "A1",
        ),
        (
            "noise",
            '<div class="ds-markdown"><span class="citation-text">body</span><span class="citation">ref</span><div role="button">copy</div><style>p{color:red}</style><script type="text/plain">script</script><svg><text>svg</text></svg><div class="user-message">Q</div><span hidden>old</span></div>',
            1,
            "body",
        ),
        (
            "boundaries",
            '<article class="ds-markdown"><p>one <em>two</em></p><p>three<br>four</p><table><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table></article>',
            1,
            "one two\nthree\nfour\n1\t2\n3\t4",
        ),
        (
            "paragraphs in table cells",
            '<div class="ds-markdown"><table><tr><td><p>A</p></td><td><p>B</p></td></tr><tr><td>C</td><td><div>D</div></td></tr></table></div>',
            1,
            "A\tB\nC\tD",
        ),
        (
            "no layout box",
            '<div class="ds-markdown" style="display:contents">background</div>',
            1,
            "background",
        ),
    ]
    for label, html, count, text in cases:
        page.set_content(html)
        d = json.loads(page.evaluate(scripts["poll"]))
        check(label, d.get("count") == count and d["text"] == text)
    page.close()
    if corner.exists():
        csp = browser.new_page()
        csp.set_content(
            """<meta http-equiv="Content-Security-Policy" content="style-src 'none'"><body>fixture</body>"""
        )
        csp.evaluate(corner.read_text(encoding="utf8"))
        check(
            "CSP blocked stylesheet",
            csp.evaluate("!document.querySelector('#__pocketai_corner_clip__').sheet"),
        )
        check(
            "CSP fallback",
            csp.evaluate("getComputedStyle(document.body).clipPath.includes('12px')"),
        )
        csp.evaluate(
            "document.body.style.setProperty('height','65%','important');window.__pocketaiSetCornerRadius(0)"
        )
        check(
            "CSP restore",
            csp.evaluate(
                "document.body.style.height==='65%' && getComputedStyle(document.body).clipPath==='none'"
            ),
        )
        csp.close()
    print("DOM adversarial failures", sorted(set(failures)), flush=True)
    assert not failures, failures


with sync_playwright() as pw:
    browser = pw.chromium.launch(
        channel="chrome",
        headless=True,
        args=["--disable-gpu", "--disable-background-networking"],
    )
    page = browser.new_page()
    page.set_content(
        '<textarea id="chat-input" style="width:300px;height:80px"></textarea><main></main>'
    )
    assert page.evaluate(scripts["insert"]) == "filled"
    page.locator("textarea").fill("user draft")
    assert page.evaluate(scripts["insert"]) == "draft"
    assert page.locator("textarea").input_value() == "user draft"
    released = page.evaluate("!window.__pocketDraft")
    print("draft marker released", released)
    if "--check" in sys.argv:
        assert released
    page.evaluate("document.querySelector('textarea').value=''")
    assert page.evaluate(scripts["insert"]) == "filled"
    page.locator("textarea").press("Enter")
    assert page.evaluate(scripts["insert"]) == "draft"
    corner = BENCH_DIR / "corner.js"
    if sys.platform == "win32" and "--check" in sys.argv:
        assert corner.is_file(), "Run the Rust probe first"
    if corner.exists():
        frame = browser.new_page()
        frame.set_content(
            '<html style="background-color:rgb(30, 40, 50);height:92%;overflow:auto"><body style="height:83%"><p>frame</p></body></html>'
        )
        frame.evaluate(corner.read_text(encoding="utf8"))
        result = frame.evaluate(
            """()=>{
          const obs=new MutationObserver(()=>{});
          obs.observe(document.head,{subtree:true,childList:true,characterData:true});
          const start=performance.now();
          for(let i=0;i<1000;i++)window.__pocketaiSetCornerRadius(12);
          const ms=performance.now()-start, mutations=obs.takeRecords().length;
          obs.disconnect();
          const clipped=getComputedStyle(document.body).clipPath;
          window.__pocketaiSetCornerRadius(0);
          return {ms,mutations,clipped,root:document.documentElement.style.height,
                  body:document.body.style.height,overflow:document.documentElement.style.overflow, bodyOverflow:document.body.style.overflow,
                  color:document.documentElement.style.backgroundColor};
        }"""
        )
        print("frame repeat", result, flush=True)
        if "--check" in sys.argv:
            assert result["mutations"] == 0 and "12px" in result["clipped"]
            assert (
                result["root"] == "92%"
                and result["body"] == "83%"
                and result["overflow"] == "auto"
            )
            assert result["bodyOverflow"] == ""
            assert result["color"] == "rgb(30, 40, 50)"
            frame.evaluate(
                "document.querySelector('#__pocketai_corner_clip__').remove();window.__pocketaiSetCornerRadius(8)"
            )
            assert "8px" in frame.evaluate("getComputedStyle(document.body).clipPath")
            frame.evaluate("window.__pocketaiSetCornerRadius(0)")
            assert frame.evaluate("getComputedStyle(document.body).clipPath") == "none"
            frame.evaluate("window.__pocketaiSetCornerRadius(8)")
            frame.evaluate(
                "document.documentElement.style.backgroundColor='rgb(0,0,0)'"
            )
            frame.wait_for_function(
                "getComputedStyle(document.body).backgroundColor==='rgb(0, 0, 0)'",
                timeout=2000,
            )
        frame.close()
    for n in [10, 250, 1000]:
        page.evaluate(
            """n=>document.querySelector('main').innerHTML=Array.from({length:n},(_,i)=>
        '<div class="user-message"><div class="markdown">user</div></div>'+
        '<div class="ds-markdown"><div class="markdown">answer'+i+'</div><span class="citation">ignore</span>'+
        '<button>copy</button><div class="ds-think-content">ignore</div></div>').join('')""",
            n,
        )

        def check(count, text):
            data = json.loads(page.evaluate(scripts["poll"]))
            assert (
                data["count"] == count
                and data["text"] == text
                and data["status"] == "done"
            ), data

        check(n, f"answer{n-1}")
        run = (
            """() => {const poll=()=>("""
            + scripts["poll"]
            + """);return Array.from({length:21},()=>{
          const t=performance.now();poll();return performance.now()-t;})}"""
        )
        result = stats(page.evaluate(run))
        print("poll", n, "p50/p95 ms", result, flush=True)
        page.evaluate(
            "document.querySelector('main').lastChild.firstChild.firstChild.data='revised'"
        )
        check(n, "revised")
        page.evaluate("document.querySelector('main').lastChild.classList.add('think')")
        check(n - 1, f"answer{n-2}")
        page.evaluate("document.querySelector('main').lastChild.remove()")
        check(n - 1, f"answer{n-2}")
        if "--check" in sys.argv and n == 1000:
            assert result[0] < 30, result
    page.evaluate(
        """document.querySelector("main").innerHTML='<div role="dialog" style="width:240px;height:240px">请先登录</div>'"""
    )
    assert json.loads(page.evaluate(scripts["poll"]))["status"] == "needs-auth"
    adversarial(browser)
    browser.close()
