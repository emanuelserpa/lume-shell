"""Shared network configuration and stdlib HTTP helpers for standalone scripts."""
from __future__ import annotations

import json
from pathlib import Path
import socket
import time
import urllib.error
import urllib.parse
import urllib.request


def prefer_ipv4_resolution():
    """Keep urllib from waiting on unreachable advertised IPv6 routes."""
    original_getaddrinfo = socket.getaddrinfo

    def getaddrinfo_ipv4(host, port, family=0, type=0, proto=0, flags=0):
        return original_getaddrinfo(host, port, socket.AF_INET, type, proto, flags)

    socket.getaddrinfo = getaddrinfo_ipv4


def _build_https_request(
    url: str,
    params: dict | None = None,
    user_agent: str = "lume-shell/1.0",
    headers: dict[str, str] | None = None,
) -> urllib.request.Request:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https":
        raise ValueError("URL deve usar HTTPS")
    target = url
    if params:
        sep = "&" if parsed.query else "?"
        target = f"{url}{sep}{urllib.parse.urlencode(params)}"
    req_headers = {"User-Agent": user_agent}
    if headers:
        req_headers.update(headers)
    return urllib.request.Request(target, headers=req_headers)


def http_get_json(
    url: str,
    params: dict | None = None,
    timeout: float = 10.0,
    user_agent: str = "lume-shell/1.0",
    headers: dict[str, str] | None = None,
    retries: int = 0,
    retry_delay: float = 1.0,
    max_bytes: int = 4 * 1024 * 1024,
):
    """Fetch HTTPS JSON via urllib with explicit timeout, retry and size cap."""
    req = _build_https_request(
        url,
        params=params,
        user_agent=user_agent,
        headers={"Accept": "application/json", **(headers or {})},
    )
    attempts = max(0, int(retries)) + 1
    for attempt in range(attempts):
        try:
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                raw = resp.read(max_bytes + 1)
            if len(raw) > max_bytes:
                raise ValueError("Resposta JSON excede o limite permitido")
            return json.loads(raw.decode("utf-8"))
        except urllib.error.HTTPError as exc:
            if 400 <= exc.code < 500 or attempt + 1 >= attempts:
                raise
        except (urllib.error.URLError, TimeoutError, OSError):
            if attempt + 1 >= attempts:
                raise
        time.sleep(retry_delay)


def http_download_file(
    url: str,
    target: Path,
    timeout: float = 25.0,
    user_agent: str = "lume-shell/1.0",
    max_bytes: int = 25 * 1024 * 1024,
    allowed_content_type_prefix: str = "image/",
) -> Path:
    """Stream an HTTPS download atomically via a temporary file with size/MIME checks."""
    req = _build_https_request(url, user_agent=user_agent)
    temp = target.with_suffix(target.suffix + ".part")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            ctype = str(resp.headers.get("content-type") or "").lower()
            if allowed_content_type_prefix and ctype and not ctype.startswith(allowed_content_type_prefix):
                raise ValueError(f"Conteúdo inesperado (não é imagem): {ctype}")
            total = 0
            with temp.open("wb") as fh:
                while True:
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    total += len(chunk)
                    if total > max_bytes:
                        raise ValueError("Imagem excede o limite de 25 MiB")
                    fh.write(chunk)
        if temp.stat().st_size == 0:
            raise ValueError("Arquivo baixado vazio")
        temp.replace(target)
        return target
    except Exception:
        temp.unlink(missing_ok=True)
        raise
