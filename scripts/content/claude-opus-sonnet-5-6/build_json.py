#!/usr/bin/env python3
"""Seed the Claude Opus 5.6 / Sonnet 5.6 release blog (EN copied to every locale).

Blog: /docs/blogs/claude-opus-5-6-sonnet-5-6-release-business-guide

TenthMatrix original: self-canonical, in the sitemap. Facts from Anthropic's release
announcement (December 2026), rewritten in our own words. Diagrams are our own
(scripts/content/claude-opus-sonnet-5-6/diagrams.py).

Tags (existing): claude 1020, anthropic 973, llm 975, ai-agents 974, developer-tools 959, ai 956.

Run from the repo root:
  python3 scripts/content/claude-opus-sonnet-5-6/diagrams.py
  python3 scripts/content/claude-opus-sonnet-5-6/build_json.py "$PWD"
then `node scripts/fetchBlogs.mjs` and `npm run sitemap`.
"""
import json
import os
import re
import sys
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent
ROOT = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else SCRIPT.parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from lib.articles_locales import ARTICLE_LOCALES  # noqa: E402

blog_html = (SCRIPT / "blog-body.html").read_text(encoding="utf-8")

BLOCKED = [
    r"claude\.ai/",
    r"sk-ant-[A-Za-z0-9]",
    r"Bearer\s+[A-Za-z0-9._-]{20,}",
    r"192\.168\.",
    r"10\.4[23]\.",
    r'href="/[a-z]{2}/articles/',
]
for pat in BLOCKED:
    if re.search(pat, blog_html, re.I):
        sys.exit(f"blog body contains blocked pattern /{pat}/")

slug = "claude-opus-5-6-sonnet-5-6-release-business-guide"
img = "/img/claude-opus-sonnet-5-6"
cover = f"{img}/claude-opus-sonnet-5-6-cover.svg"
published = "2026-12-22"

blog = {
    "uuid": "blog-claude-opus-sonnet-5-6-001",
    "internal_id": 1053,
    "slug": slug,
    "title": "Claude Opus 5.6 and Sonnet 5.6: What's New, Key Benefits and What to Check Before You Switch",
    "sub_title": (
        "Anthropic's new Opus and Sonnet models are better at coding, agentic and professional work "
        "at the same prices. Here is what they are good at and how to upgrade safely."
    ),
    "excerpt": (
        "Claude Opus 5.6 and Sonnet 5.6 are out at the same prices as 5.5: Opus for long, complex engineering "
        "and vision work, Sonnet for everyday coding and assistants. Thinking is always on and effort defaults to "
        "Medium, so check your API requests before you switch."
    ),
    "meta_title": "Claude Opus 5.6 & Sonnet 5.6: Benefits, Pricing & Migration",
    "meta_description": (
        "Claude Opus 5.6 ($4/$20) and Sonnet 5.6 ($2/$10): what's new, key business benefits, which to use, "
        "and the API changes to check before you switch."
    ),
    "meta_keywords": (
        "Claude Opus 5.6, Claude Sonnet 5.6, claude-opus-5-6, claude-sonnet-5-6, Anthropic, Claude API, "
        "model migration, preserved thinking, adaptive thinking, effort, structured outputs, fast mode, "
        "AI coding, AI agents, LLM pricing"
    ),
    "cover_image": cover,
    "images": [
        {
            "url": cover,
            "id": 1053,
            "is_cover": True,
            "width": 1200,
            "height": 630,
            "alt": "Claude Opus 5.6 and Claude Sonnet 5.6 side by side with model IDs, prices and what each is best at",
        }
    ],
    "content": blog_html,
    "user_id": 1,
    "user": {
        "id": 1,
        "uuid": "usr-001",
        "username": "balinder",
        "email": "balinder@workstation.co.uk",
        "first_name": "Balinder",
        "last_name": "Walia",
        "active": True,
        "created_at": "2025-05-19 15:25:06",
        "updated_at": "2025-05-19 15:25:06",
    },
    "tags": [
        {"name": "claude", "id": 1020},
        {"name": "anthropic", "id": 973},
        {"name": "llm", "id": 975},
        {"name": "ai-agents", "id": 974},
        {"name": "developer-tools", "id": 959},
        {"name": "ai", "id": 956},
    ],
    "created_at": f"{published}T10:00:00Z",
    "updated_at": f"{published}T10:00:00Z",
    "published_date": published,
    "status": True,
}

def write_json(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


write_json(ROOT / f"src/app/data/blogs/{slug}.json", blog)
write_json(ROOT / f"src/app/data/en/blogs/{slug}.json", blog)
for locale in [l for l in ARTICLE_LOCALES if l != "en"]:
    loc_dir = ROOT / f"src/app/data/{locale}/blogs"
    loc_path = loc_dir / f"{slug}.json"
    if loc_dir.exists() and (not loc_path.exists() or os.environ.get("RESEED_LOCALES") == "1"):
        write_json(loc_path, blog)

print(f"Wrote blog {slug}")
