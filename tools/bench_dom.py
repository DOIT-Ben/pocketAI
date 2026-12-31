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
    browser.close()
