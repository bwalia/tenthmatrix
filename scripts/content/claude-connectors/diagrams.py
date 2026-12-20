#!/usr/bin/env python3
"""Draw the Claude connectors blog + technical-note diagrams (our own drawings).

Run from the repo root: python3 scripts/content/claude-connectors/diagrams.py
Writes public/img/claude-connectors/*.svg
"""
from pathlib import Path
from xml.sax.saxutils import escape as e

OUT = Path(__file__).resolve().parents[3] / "public/img/claude-connectors"
SANS = "Poppins, system-ui, -apple-system, 'Segoe UI', sans-serif"
MONO = "ui-monospace, SFMono-Regular, Menlo, monospace"
INK, MUTED, LINE = "#0d1d21", "#5b6d72", "#44565b"
C = {
    "": ("#ffffff", "#d3dedb"),
    "grey": ("#eef2f1", "#8a9a9e"),
    "green": ("#ddf1ec", "#00806b"),
    "amber": ("#fcefd9", "#a85f00"),
    "purple": ("#ece9fb", "#5847c2"),
    "red": ("#fde7e7", "#c2373a"),
    "dark": ("#0d1d21", "#0d1d21"),
}
GREEN, AMBER, PURPLE, RED = "#00806b", "#a85f00", "#5847c2", "#c2373a"


class Svg:
    def __init__(self, w, h, title, bg="#ffffff"):
        self.w, self.h, self.title, self.bg, self.parts = w, h, title, bg, []

    def add(self, s):
        self.parts.append(s)

    def rect(self, x, y, w, h, v="", rx=8, sw=1.3):
        f, s = C[v]
        self.add(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" fill="{f}" stroke="{s}" stroke-width="{sw}"/>')

    def text(self, x, y, t, size=13, anchor="start", mono=False, col=MUTED, weight="400"):
        self.add(
            f'<text x="{x}" y="{y}" text-anchor="{anchor}" fill="{col}" font-family="{MONO if mono else SANS}" '
            f'font-size="{size}" font-weight="{weight}">{e(t)}</text>'
        )

    def arrow(self, x1, y1, x2, y2, col=LINE, w=1.6, dash=False):
        d = ' stroke-dasharray="6 5"' if dash else ""
        self.add(f'<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{col}" stroke-width="{w}"{d} marker-end="url(#ah)"/>')

    def write(self, name):
        defs = (
            '<defs><marker id="ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">'
            f'<path d="M0,0 L10,5 L0,10 z" fill="{LINE}"/></marker></defs>'
        )
        svg = (
            f'<?xml version="1.0" encoding="UTF-8"?>\n<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {self.w} {self.h}" '
            f'width="{self.w}" height="{self.h}" role="img"><title>{e(self.title)}</title>{defs}'
            f'<rect width="{self.w}" height="{self.h}" fill="{self.bg}"/>' + "".join(self.parts) + "</svg>\n"
        )
        (OUT / name).write_text(svg, encoding="utf-8")



OUT.mkdir(parents=True, exist_ok=True)

# 1. Cover: Claude in the middle, your apps around it, connected through connectors.
s = Svg(1200, 630, "Claude connectors: Claude reaching the apps your business already uses, with your permissions", bg="#f6f8f7")
s.text(60, 80, "Claude connectors", 44, col=INK, weight="700")
s.text(60, 122, "Bring the tools you already use into every Claude conversation", 20)
s.rect(470, 270, 260, 110, "dark", rx=18)
s.text(600, 318, "Claude", 30, "middle", col="#ffffff", weight="700")
s.text(600, 350, "chat · Cowork · Claude Code", 14, "middle", col="#c9d6d3")
apps = [
    (90, 190, "Email & calendar", "green"), (90, 330, "Files & docs", "green"), (90, 470, "Chat & messaging", "green"),
    (880, 190, "CRM & sales", "purple"), (880, 330, "Projects & tickets", "purple"), (880, 470, "Your own systems", "amber"),
]
for x, y, label, v in apps:
    s.rect(x, y, 230, 70, v, rx=12)
    s.text(x + 115, y + 42, label, 18, "middle", col=INK, weight="600")
    if x < 600:
        s.arrow(470, 325, x + 232, y + 35, dash=True)
    else:
        s.arrow(730, 325, x - 2, y + 35, dash=True)
s.text(600, 590, "Each person connects with their own account · Claude only sees what they can see", 16, "middle", col=MUTED)
s.write("claude-connectors-cover.svg")

# 2. Skills, connectors, plugins and where each runs.
s = Svg(1200, 560, "Skills teach Claude how, connectors give it access, plugins bundle both into one install")
s.text(600, 52, "Skills, connectors and plugins", 28, "middle", col=INK, weight="700")
cols = [
    (60, "Skills", "green", ["Instructions for a task", "e.g. our weekly report process", "Teach Claude HOW"]),
    (440, "Connectors (MCP)", "purple", ["Access to an app or data", "e.g. Drive, Slack, your CRM", "Give Claude ACCESS"]),
    (820, "Plugins", "amber", ["Skills + connectors", "+ commands and agents", "ONE install, synced"]),
]
for x, title, v, lines in cols:
    s.rect(x, 90, 320, 230, v, rx=14)
    s.text(x + 160, 136, title, 22, "middle", col=INK, weight="700")
    for i, ln in enumerate(lines):
        s.text(x + 160, 186 + i * 40, ln, 16, "middle", col=INK if i == 2 else MUTED, weight="600" if i == 2 else "400")
s.arrow(380, 205, 436, 205)
s.arrow(760, 205, 816, 205)
s.text(600, 372, "Where they run", 18, "middle", col=INK, weight="700")
rows = [("Chat (web, desktop, mobile)", "skills · commands · connectors"),
        ("Cowork", "skills · commands · connectors · agents"),
        ("Claude Code", "skills · commands · connectors · agents · hooks")]
for i, (a, b) in enumerate(rows):
    y = 396 + i * 50
    s.rect(160, y, 880, 40, "grey", rx=8)
    s.text(185, y + 26, a, 15, col=INK, weight="600")
    s.text(1015, y + 26, b, 15, "end", mono=True)
s.write("claude-skills-connectors-plugins.svg")

# 3. Technical: how Claude reaches a custom connector.
s = Svg(1200, 600, "How Claude reaches a custom connector: from Anthropic's cloud over HTTPS to your remote MCP server, with OAuth sign-in, or locally through a desktop extension or MCP tunnel")
s.text(600, 50, "How Claude reaches your MCP server", 28, "middle", col=INK, weight="700")
s.rect(50, 110, 300, 140, "dark", rx=14)
s.text(200, 160, "Claude", 24, "middle", col="#ffffff", weight="700")
s.text(200, 192, "runs in Anthropic's cloud", 14, "middle", col="#c9d6d3")
s.text(200, 218, "claude.ai · Desktop · Cowork", 13, "middle", col="#c9d6d3")
s.rect(450, 110, 320, 140, "purple", rx=14)
s.text(610, 152, "Your remote MCP server", 19, "middle", col=INK, weight="700")
s.text(610, 184, "https://mcp.example.com/mcp", 14, "middle", mono=True)
s.text(610, 212, "Streamable HTTP · port 443", 14, "middle")
s.text(610, 236, "tools · prompts · resources", 13, "middle")
s.rect(870, 110, 280, 140, "green", rx=14)
s.text(1010, 160, "Your API / database", 19, "middle", col=INK, weight="700")
s.text(1010, 192, "checks the user's own", 14, "middle")
s.text(1010, 214, "permissions", 14, "middle")
s.arrow(350, 180, 446, 180)
s.text(398, 168, "MCP", 12, "middle", mono=True)
s.arrow(770, 180, 866, 180)
s.rect(450, 300, 320, 110, "amber", rx=14)
s.text(610, 336, "OAuth sign-in (per user)", 17, "middle", col=INK, weight="700")
s.text(610, 364, "CIMD (recommended) · DCR · own client", 13, "middle")
s.text(610, 390, "redirect: claude.ai/api/mcp/auth_callback", 12, "middle", mono=True)
s.arrow(610, 296, 610, 254, dash=True)
s.rect(50, 460, 520, 100, "grey", rx=14)
s.text(310, 496, "Not on the public internet?", 17, "middle", col=INK, weight="700")
s.text(310, 524, "Enterprise: MCP tunnel · or allow Anthropic's IP ranges", 14, "middle")
s.text(310, 546, "Desktop: package it as a local .mcpb desktop extension", 14, "middle")
s.rect(630, 460, 520, 100, "red", rx=14)
s.text(890, 496, "Limits on claude.ai and Desktop", 17, "middle", col=INK, weight="700")
s.text(890, 524, "~150,000-character tool results · 240 s per tool call", 14, "middle")
s.text(890, 546, "Claude Code: MAX_MCP_OUTPUT_TOKENS · MCP_TOOL_TIMEOUT", 13, "middle", mono=True)
s.write("claude-connector-architecture.svg")
print("wrote 3 diagrams")
