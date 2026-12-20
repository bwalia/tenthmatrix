#!/usr/bin/env python3
"""Seed the Claude Code December 2026 update blog (EN copied to every locale).

Blog: /docs/blogs/claude-code-voice-conversations-desktop-updates-december-2026

TenthMatrix original (not in migration/manifest.json): self-canonical, in the sitemap.
Facts from Anthropic's Claude Code product update email (December 2026), rewritten in
our own words. Screenshots are Anthropic's illustrations from that update, credited in
captions; the keys and emails in 05-broadcast-mode are Anthropic's made-up examples.

Tags (existing): claude-code 979, claude 1020, anthropic 973, ai-agents 974,
developer-tools 959, automation 955.

Run from the repo root:
  python3 scripts/content/claude-code-voice-december-2026/build_json.py "$PWD"
then `node scripts/fetchBlogs.mjs` (pages/, tags/, search index) and `npm run sitemap`.
Locale bodies stay English until translated.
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

slug = "claude-code-voice-conversations-desktop-updates-december-2026"
img = "/img/blog/claude-code-voice-december-2026"
cover = f"{img}/cover.webp"
published = "2026-12-20"

blog = {
    "uuid": "blog-claude-code-voice-dec-2026-001",
    "internal_id": 1051,
    "slug": slug,
    "title": "Claude Code Now Talks Back: Voice Conversations, Replies While It Works and New Desktop Features",
    "sub_title": (
        "What Anthropic's December 2026 Claude Code update adds, the key benefit of each feature, "
        "and what to check before your team turns it on"
    ),
    "excerpt": (
        "You can now talk to Claude Code and hear it answer while it works, and on desktop it replies to quick "
        "messages without stopping. Plus image diffs, a drafted CLAUDE.md, SSH sessions, broadcast mode and a "
        "Stop hook that makes Claude run your tests."
    ),
    "meta_title": "Claude Code Voice Conversations & December 2026 Updates",
    "meta_description": (
        "Claude Code December 2026 update: voice conversations (beta), replies while it works, image diffs, "
        "drafted CLAUDE.md, SSH sessions, broadcast mode, and the key benefits of each."
    ),
    "meta_keywords": (
        "Claude Code, Claude Code voice, voice conversations, Claude Code desktop, reply while working, "
        "CLAUDE.md, SSH sessions, broadcast mode, auto-compact, MCP skills, Sonnet 5.5, Claude Duet, "
        "Stop hook, Claude Code hooks, Anthropic, AI coding agents, developer tools"
    ),
    "cover_image": cover,
    "images": [
        {
            "url": cover,
            "id": 1051,
            "is_cover": True,
            "width": 1200,
            "height": 630,
            "alt": "A voice call in the Claude Code desktop app: the user asks why a test is failing and Claude answers out loud",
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
        {"name": "claude-code", "id": 979},
        {"name": "claude", "id": 1020},
        {"name": "anthropic", "id": 973},
        {"name": "ai-agents", "id": 974},
        {"name": "developer-tools", "id": 959},
        {"name": "automation", "id": 955},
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
