import base64
import gzip
import json
import os
import tempfile
import threading
import time
import unittest
from http.server import ThreadingHTTPServer
from urllib import error, request

import receiver

# Minimal valid 1x1 PNG
PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+X2dIAAAAASUVORK5CYII="
)


class ReceiverTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        receiver.STORE = os.path.join(self.tmp.name, "feedback.jsonl")
        receiver.STATUS_STORE = os.path.join(self.tmp.name, "status.json")
        receiver.UPLOAD_DIR = os.path.join(self.tmp.name, "uploads")
        receiver.ADMIN_USER = "doitben"
        receiver.ADMIN_PASSWORD = "test-strong-secret-password-99"
        receiver.RECENT.clear()
        receiver.LIMIT_PER_WINDOW = 20

        # Seed one legacy record without id/tags/images
        with open(receiver.STORE, "w", encoding="utf-8") as fh:
            fh.write(json.dumps({"time": 1700000000, "ip": "1.2.3.4", "version": "v1.2.0", "text": "legacy"}) + "\n")

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), receiver.Handler)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.tmp.cleanup()

    def _auth_header(self, user="doitben", pwd="test-strong-secret-password-99"):
        tok = base64.b64encode(f"{user}:{pwd}".encode("utf-8")).decode("ascii")
        return {"Authorization": f"Basic {tok}"}

    def _req(self, path, method="GET", payload=None, headers=None):
        hdrs = dict(headers or {})
        body = None
        if payload is not None:
            body = json.dumps(payload).encode("utf-8")
            hdrs["Content-Type"] = "application/json; charset=utf-8"
        req = request.Request(f"http://127.0.0.1:{self.port}{path}", data=body, headers=hdrs, method=method)
        try:
            with request.urlopen(req, timeout=5) as resp:
                return resp.status, resp.read(), dict(resp.headers)
        except error.HTTPError as e:
            return e.code, e.read(), dict(e.headers)

    def test_v1_plain_text_backward_compatible(self):
        code, raw, _ = self._req(
            "/feedback",
            "POST",
            {"app": "pocketAI", "version": "v1.2.9", "category": "问题", "text": "旧版纯文本提交"},
            {"X-Real-IP": "10.0.0.1"},
        )
        self.assertEqual(code, 201)
        data = json.loads(raw.decode("utf-8"))
        self.assertTrue(data["ok"])
        self.assertTrue(data["id"].startswith("FB-"))
        self.assertEqual(data["saved_images"], 0)

    def test_tags_and_png_upload_full_private_closed_loop(self):
        code, raw, _ = self._req(
            "/feedback",
            "POST",
            {
                "app": "pocketAI",
                "version": "v0.1.0",
                "category": "建议",
                "tags": ["截图提问", "界面美化"],
                "text": "附带一张测试截图",
                "contact": "user@example.com",
                "images": [{"mime": "image/png", "data": base64.b64encode(PNG_1X1).decode("ascii")}],
            },
            {"X-Real-IP": "10.0.0.2"},
        )
        self.assertEqual(code, 201)
        res = json.loads(raw.decode("utf-8"))
        fb_id = res["id"]
        self.assertEqual(res["saved_images"], 1)

        # Unauthenticated admin requests MUST fail with 401
        for p in ("/admin/", "/admin/api/items", f"/admin/img/{fb_id}_1.png"):
            st, _, _ = self._req(p)
            self.assertEqual(st, 401, f"Expected 401 for unauthenticated {p}")

        # Wrong password MUST fail with 401
        st_bad, _, _ = self._req("/admin/api/items", headers=self._auth_header(pwd="wrong"))
        self.assertEqual(st_bad, 401)

        # Authenticated admin reads items (including legacy + new item)
        st, items_raw, _ = self._req("/admin/api/items", headers=self._auth_header())
        self.assertEqual(st, 200)
        items = json.loads(items_raw.decode("utf-8"))["items"]
        self.assertEqual(len(items), 2)
        newest = items[0]
        self.assertEqual(newest["id"], fb_id)
        self.assertEqual(newest["tags"], ["截图提问", "界面美化"])
        self.assertEqual(newest["images"], [f"{fb_id}_1.png"])
        self.assertEqual(items[1]["id"], "LEGACY-001")

        # Authenticated admin downloads exact PNG bytes
        st_img, img_raw, img_hdrs = self._req(f"/admin/img/{fb_id}_1.png", headers=self._auth_header())
        self.assertEqual(st_img, 200)
        self.assertEqual(img_raw, PNG_1X1)
        self.assertEqual(img_hdrs.get("X-Content-Type-Options"), "nosniff")

        # Path traversal rejected
        st_trav, _, _ = self._req("/admin/img/../../etc/passwd", headers=self._auth_header())
        self.assertEqual(st_trav, 400)

        # Mark item resolved
        st_upd, _, _ = self._req(
            "/admin/api/status",
            "POST",
            {"id": fb_id, "status": "resolved"},
            headers=self._auth_header(),
        )
        self.assertEqual(st_upd, 200)
        _, items_raw2, _ = self._req("/admin/api/items", headers=self._auth_header())
        self.assertEqual(json.loads(items_raw2.decode("utf-8"))["items"][0]["status"], "resolved")

    def test_rejects_fake_image_magic_and_too_many_images(self):
        fake = base64.b64encode(b"<html>not a png</html>").decode("ascii")
        code, _, _ = self._req(
            "/feedback",
            "POST",
            {"text": "bad img", "images": [{"mime": "image/png", "data": fake}]},
            {"X-Real-IP": "10.0.0.3"},
        )
        self.assertEqual(code, 400)

        valid_b64 = base64.b64encode(PNG_1X1).decode("ascii")
        code4, _, _ = self._req(
            "/feedback",
            "POST",
            {"text": "4 imgs", "images": [{"mime": "image/png", "data": valid_b64}] * 4},
            {"X-Real-IP": "10.0.0.4"},
        )
        self.assertEqual(code4, 400)

    def test_damaged_jsonl_line_keeps_other_feedback_available(self):
        with open(receiver.STORE, "ab") as out:
            out.write(b'{"time":2,"text":"\xb2\xe2\xca\xd4"}\n')
            out.write(b'{"time":3,"text":"after"}\n')
        status, raw, _ = self._req("/admin/api/items", headers=self._auth_header())
        self.assertEqual(status, 200)
        texts = [row["text"] for row in json.loads(raw)["items"]]
        self.assertIn("legacy", texts)
        self.assertIn("after", texts)

    def test_bom_in_store_and_status(self):
        with open(receiver.STORE, "w", encoding="utf-8-sig") as out:
            out.write('{"time":10,"text":"first"}\n')
        with open(receiver.STATUS_STORE, "w", encoding="utf-8-sig") as out:
            json.dump({"LEGACY-001": "resolved"}, out)
        status, raw, _ = self._req("/admin/api/items", headers=self._auth_header())
        self.assertEqual(status, 200)
        rows = json.loads(raw)["items"]
        self.assertEqual([(x["text"], x["status"]) for x in rows], [("first", "resolved")])

    def test_in_place_upload_edits_do_not_bypass_quota(self):
        os.makedirs(receiver.UPLOAD_DIR, exist_ok=True)
        path = os.path.join(receiver.UPLOAD_DIR, "same.png")
        with open(path, "wb") as out:
            out.write(b"a"*100)
        before = os.stat(receiver.UPLOAD_DIR)
        self.assertEqual(receiver.dir_size_bytes(receiver.UPLOAD_DIR), 100)
        for size in (512, 0):
            with open(path, "r+b") as out:
                out.truncate(size)
            os.utime(receiver.UPLOAD_DIR, ns=(before.st_atime_ns, before.st_mtime_ns))
            self.assertEqual(receiver.dir_size_bytes(receiver.UPLOAD_DIR), size)

    def test_public_items_are_detached_from_cached_nested_values(self):
        items = receiver.load_all_items()
        items[0]["tags"].append("corrupt")
        items[0]["text"] = "overwritten"
        items.clear()
        fresh = receiver.load_all_items()
        self.assertEqual(len(fresh), 1)
        self.assertEqual(fresh[0]["text"], "legacy")
        self.assertEqual(fresh[0]["tags"], [])

    def test_status_cache_reuse_external_edit_and_removal(self):
        headers = self._auth_header()
        def get():
            status, raw, _ = self._req("/admin/api/items", headers=headers)
            self.assertEqual(status, 200)
            return json.loads(raw)["items"][0]

        self.assertEqual(get()["status"], "open")
        payload = {"id": "LEGACY-001", "status": "resolved"}
        self.assertEqual(self._req("/admin/api/status", "POST", payload, headers)[0], 200)
        self.assertEqual(get()["status"], "resolved")
        signature = receiver._stat_sig(receiver.STATUS_STORE)
        self.assertEqual(self._req("/admin/api/status", "POST", payload, headers)[0], 200)
        self.assertEqual(receiver._stat_sig(receiver.STATUS_STORE), signature)
        os.remove(receiver.STATUS_STORE)
        self.assertEqual(get()["status"], "open")
        with open(receiver.STATUS_STORE, "w", encoding="utf-8") as fh:
            json.dump({"LEGACY-001": "resolved"}, fh)
        self.assertEqual(get()["status"], "resolved")
        os.remove(receiver.STORE)
        self.assertEqual(json.loads(self._req("/admin/api/items", headers=headers)[1])["items"], [])

    def test_parallel_feedback_and_status_updates(self):
        from concurrent.futures import ThreadPoolExecutor

        headers = self._auth_header()
        def submit(i):
            code, data, _ = self._req("/feedback", "POST", {"text": f"parallel {i}", "app": "pocketAI"})
            self.assertEqual(code, 201)
            item_id = json.loads(data)["id"]
            payload = {"id": item_id, "status": "resolved"}
            self.assertEqual(self._req("/admin/api/status", "POST", payload, headers)[0], 200)
            self.assertEqual(self._req("/admin/api/items", headers=headers)[0], 200)
            return item_id

        with ThreadPoolExecutor(max_workers=4) as pool:
            ids = set(pool.map(submit, range(8)))
        self.assertEqual(len(ids), 8)
        items = json.loads(self._req("/admin/api/items", headers=headers)[1])["items"]
        self.assertEqual({x["id"] for x in items if x["status"] == "resolved"}, ids)
        self.assertEqual(len(items), 9)

    def test_caches_auto_invalidate_and_gzip_admin_responses(self):
        # Warm cache via gzipped admin HTML & items API
        hdrs = {**self._auth_header(), "Accept-Encoding": "gzip"}
        st_html, raw_html, html_hdrs = self._req("/admin/", headers=hdrs)
        self.assertEqual(st_html, 200)
        self.assertEqual(html_hdrs.get("Content-Encoding"), "gzip")
        self.assertIn("pocketAI", gzip.decompress(raw_html).decode("utf-8"))

        # External append to JSONL MUST invalidate items cache automatically
        with open(receiver.STORE, "a", encoding="utf-8") as fh:
            fh.write(json.dumps({"id": "FB-20261227-ABCDEF", "time": 1700000100, "text": "x" * 600}) + "\n")
        st_items, raw_items, item_hdrs = self._req("/admin/api/items", headers=hdrs)
        self.assertEqual(st_items, 200)
        self.assertEqual(item_hdrs.get("Content-Encoding"), "gzip")
        items = json.loads(gzip.decompress(raw_items).decode("utf-8"))["items"]
        self.assertEqual(items[0]["id"], "FB-20261227-ABCDEF")

        # External upload file deletion MUST invalidate dir_size_bytes cache automatically
        os.makedirs(receiver.UPLOAD_DIR, exist_ok=True)
        fpath = os.path.join(receiver.UPLOAD_DIR, "FB-20261227-ABCDEF_1.png")
        with open(fpath, "wb") as fh:
            fh.write(PNG_1X1)
        self.assertEqual(receiver.dir_size_bytes(receiver.UPLOAD_DIR), len(PNG_1X1))
        time.sleep(0.03)
        os.remove(fpath)
        self.assertEqual(receiver.dir_size_bytes(receiver.UPLOAD_DIR), 0)


if __name__ == "__main__":
    unittest.main()
