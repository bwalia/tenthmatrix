#!/usr/bin/env python3
"""Seed the Claude connectors blog (business) + technical note (developers), EN copied to every locale.

Blog:           /docs/blogs/claude-connectors-plugins-business-guide
Technical note: /technical-notes/claude-connectors-custom-mcp-server-technical-guide

TenthMatrix originals (not in migration/manifest.json): self-canonical, in the sitemap.
Facts from the Claude marketplace (claude.com/marketplace/plugins), Anthropic's connector,
plugin and MCP-server docs (claude.com/docs) and help centre, read 20 Dec 2026, rewritten
in our own words. Code follows the documented MCP Python SDK and plugin layout; not run
against a live Claude account. Diagrams: diagrams.py -> public/img/claude-connectors/.

Tags (existing): claude 1020, anthropic 973, ai-agents 974, automation 955,
developer-tools 959, security 1021; mcp 201; new: connectors 1085.

Run from the repo root:
  python3 scripts/content/claude-connectors/diagrams.py
  python3 scripts/content/claude-connectors/build_json.py "$PWD"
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
from lib.articles_locales import ARTICLE_LOCALES, upsert_article_all_locales  # noqa: E402

blog_html = (SCRIPT / "blog-body.html").read_text(encoding="utf-8")
article_html = (SCRIPT / "article-body.html").read_text(encoding="utf-8")

# The technical note documents Claude's OAuth callback (claude.ai/api/mcp/auth_callback),
# so only artifact/chat/share links to claude.ai are blocked here.
BLOCKED = [
    r"claude\.ai/(artifact|chat|share|public|code)",
    r"sk-ant-[A-Za-z0-9]",
    r"Bearer\s+[A-Za-z0-9._-]{20,}",
    r"192\.168\.",
    r"10\.4[23]\.",
    r'href="/[a-z]{2}/articles/',
]
for name, html in (("blog", blog_html), ("article", article_html)):
    for pat in BLOCKED:
        if re.search(pat, html, re.I):
            sys.exit(f"{name} body contains blocked pattern /{pat}/")

blog_slug = "claude-connectors-plugins-business-guide"
article_code = "claude-connectors-custom-mcp-server-technical-guide"
cover = "/img/claude-connectors/claude-connectors-cover.svg"
published = "2026-12-20"
meta_keywords = (
    "Claude connectors, Claude plugins, Claude marketplace, MCP, Model Context Protocol, custom connector, "
    "remote MCP server, Claude skills, Cowork, Claude Code, Google Drive, Microsoft 365, Slack, HubSpot, "
    "Atlassian, OAuth, CIMD, DCR, desktop extension, MCPB, AI agents, business automation"
)

blog = {
    "uuid": "blog-claude-connectors-001",
    "internal_id": 1052,
    "slug": blog_slug,
    "title": "Claude Connectors for Business: Plugins, Benefits and Getting Started",
    "sub_title": (
        "How connectors, skills and plugins bring your email, files, CRM and in-house systems into Claude, "
        "the business benefits, and the guardrails to set first"
    ),
    "excerpt": (
        "Claude connectors let Claude work with the tools your business already uses, with each person's own "
        "permissions. What connectors, skills and plugins are, what's in the marketplace, the key benefits and "
        "a two-week pilot plan."
    ),
    "meta_title": "Claude Connectors & Plugins for Business | TenthMatrix",
    "meta_description": (
        "Claude connectors and plugins explained for business: connect Drive, Microsoft 365, Slack, CRM and "
        "in-house systems to Claude, the key benefits, admin controls, data and security, and how to start."
    ),
    "meta_keywords": meta_keywords,
    "cover_image": cover,
    "images": [{
        "url": cover, "id": 1052, "is_cover": True, "width": 1200, "height": 630,
        "alt": "Claude connected to email, files, chat, CRM, projects and your own systems through connectors",
    }],
    "content": blog_html,
    "user_id": 1,
    "user": {
        "id": 1, "uuid": "usr-001", "username": "balinder", "email": "balinder@workstation.co.uk",
        "first_name": "Balinder", "last_name": "Walia", "active": True,
        "created_at": "2025-05-19 15:25:06", "updated_at": "2025-05-19 15:25:06",
    },
    "tags": [
        {"name": "claude", "id": 1020},
        {"name": "connectors", "id": 1085},
        {"name": "mcp", "id": 201},
        {"name": "anthropic", "id": 973},
        {"name": "ai-agents", "id": 974},
        {"name": "automation", "id": 955},
        {"name": "security", "id": 1021},
    ],
    "created_at": f"{published}T12:00:00Z",
    "updated_at": f"{published}T12:00:00Z",
    "published_date": published,
    "status": True,
}

article_entry = {
    "id": "50064",
    "uuid": "claude-connectors-technical-guide-article-01",
    "title": "Claude Connectors Technical Guide: Custom Connectors, Remote MCP Servers and Plugins",
    "sub_title": (
        "Directory vs custom connectors vs desktop extensions, adding a connector for your organisation, "
        "OAuth and header settings, building a remote MCP server, packaging a plugin and a security checklist"
    ),
    "content": article_html,
    "type": "2",
    "status": "1",
    "code": article_code,
    "meta_title": "Claude Connectors Technical Guide: Custom MCP Servers",
    "meta_description": (
        "Add and build Claude custom connectors: remote MCP server requirements, Streamable HTTP, OAuth "
        "(CIMD, DCR), request headers, limits, desktop extensions, plugin packaging and admin security."
    ),
    "meta_keywords": meta_keywords,
    "custom_fields": None,
    "custom_assets": None,
    "user_uuid": None,
    "publish_date": "1797768000",
    "created": "2026-12-20 12:00:00",
    "uuid_business_id": "3d0d4c27-de8e-55e4-84ed-4d14eb9f721e",
    "categories": None,
    "published_date": None,
    "language_code": "en",
    "blog_type": "1",
    "image": "/img/claude-connectors/claude-connector-architecture.svg",
    "industry": "Technology",
    "cats": [
        {"cat_name": "AI Agents"},
        {"cat_name": "Claude"},
        {"cat_name": "Developer Tools"},
        {"cat_name": "Security"},
    ],
}


def write_json(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


write_json(ROOT / f"src/app/data/blogs/{blog_slug}.json", blog)
write_json(ROOT / f"src/app/data/en/blogs/{blog_slug}.json", blog)
for locale in [l for l in ARTICLE_LOCALES if l != "en"]:
    loc_dir = ROOT / f"src/app/data/{locale}/blogs"
    loc_path = loc_dir / f"{blog_slug}.json"
    if loc_dir.exists() and (not loc_path.exists() or os.environ.get("RESEED_LOCALES") == "1"):
        write_json(loc_path, blog)

upsert_article_all_locales(ROOT, article_entry)
print(f"Wrote blog {blog_slug} and technical note {article_code}")
