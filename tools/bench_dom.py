"""Runs the actual generated client scripts on a local synthetic DOM, without contacting providers."""

import json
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


scripts = json.loads(
    Path("src-tauri/target/bench.local/scripts.json").read_text(encoding="utf8")
)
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
    corner = Path("src-tauri/target/bench.local/corner.js")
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
    browser.close()
