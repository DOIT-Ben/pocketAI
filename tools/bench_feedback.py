"""Local real HTTP + headless Chromium benchmark. Run from repository root."""

import base64
import gzip
import http.client
import json
import math
import os
from pathlib import Path
import secrets
import statistics
import sys
import tempfile
import threading
import time
from http.server import ThreadingHTTPServer

import psutil
from playwright.sync_api import sync_playwright

os.environ.update(ADMIN_USER="bench", ADMIN_PASSWORD=secrets.token_hex(24))
sys.path.insert(0, str(Path("server/reflex-feedback").resolve()))
import receiver as r

del os.environ["ADMIN_PASSWORD"]


def stats(values):
    return [
        round(statistics.median(values), 3),
        round(sorted(values)[math.ceil(0.95 * len(values)) - 1], 3),
    ]


def run(folder, count):
    r.STORE, r.STATUS_STORE, r.UPLOAD_DIR = [
        str(folder / x) for x in ("inbox", "status", "images")
    ]
    with open(r.STORE, "w", encoding="utf8") as out:
        for i in range(count):
            print(
                json.dumps(
                    dict(
                        id=f"FB-20261231-{i:06X}",
                        time=i + 1,
                        text="测试 hello " * 20,
                        category="问题",
                        tags=["窗口"],
                    ),
                    ensure_ascii=False,
                ),
                file=out,
            )
    server = ThreadingHTTPServer(("127.0.0.1", 0), r.Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    host, port = server.server_address
    auth = base64.b64encode(f"{r.ADMIN_USER}:{r.ADMIN_PASSWORD}".encode()).decode()
    proc = psutil.Process()

    def request(endpoint="items", payload=None):
        with_connection = http.client.HTTPConnection(host, port, timeout=15)
        try:
            with_connection.request(
                "POST" if payload else "GET",
                "/admin/api/" + endpoint,
                payload,
                {
                    "Authorization": "Basic " + auth,
                    "Accept-Encoding": "gzip",
                    "Content-Type": "application/json",
                },
            )
            resp = with_connection.getresponse()
            data = resp.read()
            assert resp.status == 200, resp.status
            return data
        finally:
            with_connection.close()

    def sample(fn, n):
        times = []
        for i in range(n):
            start = time.perf_counter()
            data = fn(i)
            times.append((time.perf_counter() - start) * 1000)
        return stats(times), len(data), round(n * 1000 / sum(times), 2)

    try:
        print("items, p50/p95 ms, bytes, sequential req/s", count, flush=True)
        print("cold", sample(lambda _: request(), 1))
        print("hot", sample(lambda _: request(), 60))

        def status(i):
            return request(
                "status",
                json.dumps(
                    dict(id="FB-20261231-000000", status=["resolved", "open"][i % 2])
                ),
            )

        status(0)
        assert (
            json.loads(gzip.decompress(request()))["items"][-1]["status"] == "resolved"
        )
        print("repeat+read", sample(lambda _: (status(0), request())[1], 12))
        print("change+read", sample(lambda i: (status(i + 1), request())[1], 12))
        print("rss", proc.memory_info().rss, "threads", proc.num_threads(), flush=True)
        with sync_playwright() as pw:
            browser = pw.chromium.launch(
                channel="chrome",
                headless=True,
                args=["--disable-gpu", "--disable-background-networking"],
            )
            page = browser.new_page(
                http_credentials=dict(username=r.ADMIN_USER, password=r.ADMIN_PASSWORD)
            )
            page.goto(f"http://{host}:{port}/admin/")
            page.wait_for_selector(".card")
            print(
                "cards",
                page.locator(".card").count(),
                "nodes",
                page.locator("*").count(),
            )
            render_times = stats(
                page.evaluate(
                    """() => Array.from({length:9},()=>{
                const t = performance.now(); render(); void listEl.offsetHeight; return performance.now()-t;})"""
                )
            )
            print("admin render + layout ms", render_times)
            if "--check" in sys.argv:
                assert render_times[0] < 50, render_times
                page_size = page.locator(".card").count()
                assert 0 < page_size <= 50
                page.locator("#next").click()
                assert (
                    page.locator(".card .badge").first.inner_text()
                    == f"FB-20261231-{count-page_size-1:06X}"
                )
                page.locator("#prev").click()
                page.locator("#cat").select_option("建议")
                assert (
                    page.locator(".card").count() == 0
                    and page.locator("#next").is_hidden()
                )
                page.locator("#cat").select_option("all")
                page.locator("[data-toggle]").first.click()
                page.wait_for_selector(".card.resolved")
                page.locator('[data-st="resolved"]').click()
                assert page.locator(".card").count() == 2
                page.reload()
                page.wait_for_selector(".card.resolved")
            browser.close()
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pocketai-feedback-") as tmp:
        run(Path(tmp), 5000)
