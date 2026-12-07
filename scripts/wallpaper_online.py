"""Online wallpaper discovery and safe download helpers (Wallhaven & Bing).

No API keys required: uses Wallhaven's public SFW search API and Bing's public
Photo of the Day JSON endpoint.
"""

from __future__ import annotations

from pathlib import Path
import re
from urllib.parse import urlparse

import requests

WALLHAVEN_API_URL = "https://wallhaven.cc/api/v1/search"
BING_ARCHIVE_URL = "https://www.bing.com/HPImageArchive.aspx"
BING_BASE_URL = "https://www.bing.com"

ALLOWED_DOWNLOAD_HOSTS = frozenset({
    "wallhaven.cc",
    "w.wallhaven.cc",
    "th.wallhaven.cc",
    "www.bing.com",
    "bing.com",
})

ALLOWED_EXTENSIONS = frozenset({".jpg", ".jpeg", ".png", ".webp"})
MAX_DOWNLOAD_BYTES = 25 * 1024 * 1024
REQUEST_TIMEOUT_S = 12
DOWNLOAD_TIMEOUT_S = 25
USER_AGENT = "lume-shell/1.0 (+https://github.com/emanuelserpa/lume-shell)"


def sanitize_filename(name: str, fallback_ext: str = ".jpg") -> str:
    """Return a safe basename restricted to [A-Za-z0-9._-] with valid image ext."""
    base = Path(str(name or "")).name
    stem = re.sub(r"[^A-Za-z0-9_-]+", "-", Path(base).stem).strip("-_") or "wallpaper"
    ext = Path(base).suffix.lower()
    if ext not in ALLOWED_EXTENSIONS:
        ext = fallback_ext if fallback_ext in ALLOWED_EXTENSIONS else ".jpg"
    return f"{stem[:80]}{ext}"


def validate_download_url(url: str) -> str:
    """Validate that url is HTTPS and points to an allowlisted image host."""
    raw = str(url or "").strip()
    parsed = urlparse(raw)
    if parsed.scheme != "https":
        raise ValueError("URL de download deve usar HTTPS")
    host = (parsed.hostname or "").lower()
    if host not in ALLOWED_DOWNLOAD_HOSTS:
        raise ValueError(f"Host não permitido para download: {host or 'desconhecido'}")
    return raw


def _http_get_json(url: str, params: dict) -> dict:
    response = requests.get(
        url,
        params=params,
        headers={"User-Agent": USER_AGENT, "Accept": "application/json"},
        timeout=REQUEST_TIMEOUT_S,
    )
    response.raise_for_status()
    payload = response.json()
    if not isinstance(payload, dict):
        raise ValueError("Resposta JSON inesperada do provedor")
    return payload


def parse_wallhaven_items(payload: dict, download_dir: Path) -> list[dict]:
    """Normalize Wallhaven search payload into a uniform gallery item schema."""
    items = []
    for entry in payload.get("data") or []:
        if not isinstance(entry, dict):
            continue
        item_id = re.sub(r"[^A-Za-z0-9_-]", "", str(entry.get("id") or ""))
        full_url = str(entry.get("path") or "").strip()
        thumbs = entry.get("thumbs") if isinstance(entry.get("thumbs"), dict) else {}
        thumb_url = str(thumbs.get("large") or thumbs.get("original") or thumbs.get("small") or "").strip()
        if not item_id or not full_url or not thumb_url:
            continue
        ext = Path(urlparse(full_url).path).suffix.lower()
        filename = sanitize_filename(f"wallhaven-{item_id}{ext or '.jpg'}")
        local_path = download_dir / filename
        resolution = str(entry.get("resolution") or "").strip()
        category = str(entry.get("category") or "").strip().capitalize()
        items.append({
            "id": item_id,
            "source": "wallhaven",
            "title": f"{category or 'Wallhaven'} · {resolution}" if resolution else (category or item_id),
            "resolution": resolution,
            "thumbUrl": thumb_url,
            "fullUrl": full_url,
            "filename": filename,
            "downloaded": local_path.is_file() and local_path.stat().st_size > 0,
            "localPath": str(local_path),
        })
    return items


def parse_bing_items(payload: dict, download_dir: Path) -> list[dict]:
    """Normalize Bing HPImageArchive payload into a uniform gallery item schema."""
    items = []
    for entry in payload.get("images") or []:
        if not isinstance(entry, dict):
            continue
        urlbase = str(entry.get("urlbase") or "").strip()
        if not urlbase:
            continue
        startdate = re.sub(r"[^0-9]", "", str(entry.get("startdate") or "")) or "daily"
        hsh = re.sub(r"[^A-Za-z0-9]", "", str(entry.get("hsh") or ""))[:8]
        item_id = f"{startdate}-{hsh}" if hsh else startdate
        full_url = f"{BING_BASE_URL}{urlbase}_1920x1080.jpg"
        thumb_url = f"{BING_BASE_URL}{urlbase}_800x480.jpg"
        raw_title = str(entry.get("title") or "").strip()
        if not raw_title:
            raw_copyright = str(entry.get("copyright") or "")
            raw_title = raw_copyright.split("(")[0].strip() or f"Bing {startdate}"
        filename = sanitize_filename(f"bing-{item_id}.jpg")
        local_path = download_dir / filename
        items.append({
            "id": item_id,
            "source": "bing",
            "title": raw_title,
            "resolution": "1920x1080",
            "thumbUrl": thumb_url,
            "fullUrl": full_url,
            "filename": filename,
            "downloaded": local_path.is_file() and local_path.stat().st_size > 0,
            "localPath": str(local_path),
        })
    return items


def fetch_online_wallpapers(
    source: str,
    download_dir: Path,
    query: str = "",
    page: int = 1,
) -> list[dict]:
    """Fetch normalized wallpapers from Wallhaven (SFW) or Bing Photo of the Day."""
    src = str(source or "wallhaven").strip().lower()
    if src == "bing":
        payload = _http_get_json(
            BING_ARCHIVE_URL,
            {"format": "js", "idx": "0", "n": "8", "mkt": "pt-BR"},
        )
        return parse_bing_items(payload, download_dir)

    if src != "wallhaven":
        raise ValueError(f"Fonte desconhecida: {source}")

    clean_query = str(query or "").strip()[:100]
    page_num = max(1, min(50, int(page or 1)))
    params = {
        "purity": "100",
        "atleast": "1920x1080",
        "ratios": "16x9,16x10",
        "page": str(page_num),
    }
    if clean_query:
        params["q"] = clean_query
        params["sorting"] = "relevance"
    else:
        params["sorting"] = "toplist"
        params["topRange"] = "1M"

    payload = _http_get_json(WALLHAVEN_API_URL, params)
    return parse_wallhaven_items(payload, download_dir)


def download_wallpaper(url: str, filename: str, download_dir: Path) -> Path:
    """Download an allowlisted HTTPS image into download_dir atomically."""
    safe_url = validate_download_url(url)
    ext = Path(urlparse(safe_url).path).suffix.lower() or ".jpg"
    safe_name = sanitize_filename(filename, fallback_ext=ext)

    download_dir.mkdir(parents=True, exist_ok=True)
    resolved_dir = download_dir.resolve()
    target = (resolved_dir / safe_name).resolve()
    if not target.is_relative_to(resolved_dir):
        raise ValueError("Caminho de destino inválido")

    if target.is_file() and target.stat().st_size > 0:
        return target

    temp = target.with_suffix(target.suffix + ".part")
    try:
        with requests.get(
            safe_url,
            headers={"User-Agent": USER_AGENT},
            stream=True,
            timeout=DOWNLOAD_TIMEOUT_S,
        ) as resp:
            resp.raise_for_status()
            ctype = str(resp.headers.get("content-type") or "").lower()
            if ctype and not ctype.startswith("image/"):
                raise ValueError(f"Conteúdo inesperado (não é imagem): {ctype}")

            total = 0
            with temp.open("wb") as fh:
                for chunk in resp.iter_content(chunk_size=65536):
                    if not chunk:
                        continue
                    total += len(chunk)
                    if total > MAX_DOWNLOAD_BYTES:
                        raise ValueError("Imagem excede o limite de 25 MiB")
                    fh.write(chunk)
        if temp.stat().st_size == 0:
            raise ValueError("Arquivo baixado vazio")
        temp.replace(target)
        return target
    except Exception:
        temp.unlink(missing_ok=True)
        raise
