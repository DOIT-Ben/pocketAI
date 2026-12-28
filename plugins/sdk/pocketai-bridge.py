"""Zero-dependency Python client for the pocketAI Local Web-LLM Bridge."""

from __future__ import annotations

import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

DEFAULT_BRIDGE_URL = "http://127.0.0.1:37123"


def default_config_dir() -> Path:
    custom = os.environ.get("POCKETAI_CONFIG_DIR", "").strip()
    if custom:
        return Path(custom)
    if sys.platform == "win32":
        appdata = os.environ.get("APPDATA") or str(Path.home() / "AppData" / "Roaming")
        return Path(appdata) / "cloud.doitbenai.pocketai"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Application Support" / "cloud.doitbenai.pocketai"
    xdg = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(xdg) / "cloud.doitbenai.pocketai"


def discover_bridge(config_dir: Path | str | None = None) -> dict[str, Any] | None:
    base = Path(config_dir) if config_dir else default_config_dir()
    state_file = base / "bridge-state.json"
    if not state_file.is_file():
        return None
    try:
        raw = state_file.read_text(encoding="utf-8-sig")
        data = json.loads(raw)
        if not isinstance(data, dict) or not data.get("url") or not data.get("token"):
            return None
        return data
    except Exception:
        return None


class PocketAIBridge:
    def __init__(
        self,
        url: str | None = None,
        token: str | None = None,
        config_dir: Path | str | None = None,
        timeout: float = 22.0,
    ) -> None:
        discovered = discover_bridge(config_dir) if (not url or not token) else None
        self.url = str(url or (discovered or {}).get("url") or DEFAULT_BRIDGE_URL).rstrip("/")
        self.token = str(token or (discovered or {}).get("token") or "").strip()
        self.timeout = timeout

    @staticmethod
    def build_uri(
        text: str,
        *,
        client: str | None = None,
        action: str | None = None,
        instruction: str | None = None,
        context: str | None = None,
        include_context: bool = False,
        session_mode: str = "sidecar",
        source: str = "python",
    ) -> str:
        params: dict[str, str] = {"text": text, "session_mode": session_mode, "source": source}
        if client:
            params["client"] = client
        if action:
            params["action"] = action
        if instruction:
            params["instruction"] = instruction
        if include_context and context:
            params["include_context"] = "1"
            params["context"] = context
        return "pocketai://ask?" + urllib.parse.urlencode(params)

    def _request(
        self,
        path: str,
        method: str = "GET",
        payload: dict[str, Any] | None = None,
        need_auth: bool = True,
    ) -> dict[str, Any]:
        headers: dict[str, str] = {}
        if need_auth:
            if not self.token:
                raise RuntimeError("Missing pocketAI Bridge token")
            headers["Authorization"] = f"Bearer {self.token}"
        data = None
        if payload is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        req = urllib.request.Request(f"{self.url}{path}", data=data, headers=headers, method=method)
        # Bypass system proxies strictly for loopback bridge calls.
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with opener.open(req, timeout=self.timeout) as resp:
            return json.loads(resp.read().decode("utf-8"))

    def health(self) -> dict[str, Any]:
        return self._request("/v1/bridge/health", "GET", None, need_auth=False)

    def actions(self) -> dict[str, Any]:
        return self._request("/v1/bridge/actions", "GET", None, need_auth=True)

    def ask(
        self,
        text: str,
        *,
        client: str | None = None,
        action: str | None = None,
        instruction: str | None = None,
        context: str | None = None,
        include_context: bool = False,
        session_mode: str = "sidecar",
        source: str = "python",
    ) -> dict[str, Any]:
        body: dict[str, Any] = {
            "text": text,
            "include_context": include_context,
            "session_mode": session_mode,
            "source": source,
        }
        if client:
            body["client"] = client
        if action:
            body["action"] = action
        if instruction:
            body["instruction"] = instruction
        if context:
            body["context"] = context
        return self._request("/v1/bridge/ask", "POST", body, need_auth=True)

    def complete(
        self,
        conversation: list[dict[str, str]],
        *,
        mode: str = "next_prompts",
        draft: str | None = None,
        count: int = 3,
        provider: str = "auto",
        client: str | None = None,
        user_initiated: bool = False,
    ) -> dict[str, Any]:
        body: dict[str, Any] = {
            "mode": mode,
            "conversation": conversation,
            "count": count,
            "provider": provider,
            "user_initiated": user_initiated,
        }
        if draft is not None:
            body["draft"] = draft
        if client:
            body["client"] = client
        return self._request("/v1/bridge/complete", "POST", body, need_auth=True)

    def quick_answer(
        self,
        text: str,
        *,
        client: str | None = None,
        action: str | None = None,
        instruction: str | None = None,
        context: str | None = None,
        include_context: bool = False,
        provider: str = "auto",
    ) -> dict[str, Any]:
        body: dict[str, Any] = {
            "text": text,
            "include_context": include_context,
            "provider": provider,
        }
        if client:
            body["client"] = client
        if action:
            body["action"] = action
        if instruction:
            body["instruction"] = instruction
        if context:
            body["context"] = context
        return self._request("/v1/bridge/quick-answer", "POST", body, need_auth=True)
