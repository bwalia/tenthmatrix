#!/usr/bin/env python3
"""Draw the Claude Opus 5.6 / Sonnet 5.6 blog diagrams (our own drawings).

Run from the repo root: python3 scripts/content/claude-opus-sonnet-5-6/diagrams.py
Writes public/img/claude-opus-sonnet-5-6/*.svg
"""
from pathlib import Path
from xml.sax.saxutils import escape as e

OUT = Path(__file__).resolve().parents[3] / "public/img/claude-opus-sonnet-5-6"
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

# 1. Cover: the two new models side by side with price and what each is for.
s = Svg(1200, 630, "Claude Opus 5.6 and Claude Sonnet 5.6: two new Claude models at the same prices as 5.5", bg="#f6f8f7")
s.text(60, 80, "Claude Opus 5.6 & Sonnet 5.6", 44, col=INK, weight="700")
s.text(60, 122, "Better models, same prices. What changes for your business and your code.", 20)
cards = [
    (60, "purple", "Claude Opus 5.6", "claude-opus-5-6", "$4 in / $20 out per MTok",
     ["Complex engineering work", "Hours of work, little steering", "Reads charts, drawings, screens", "Builds designs and simulations"]),
    (630, "green", "Claude Sonnet 5.6", "claude-sonnet-5-6", "$2 in / $10 out per MTok",
     ["Fits your project's conventions", "Checks its work, explains changes", "Tracks a day of messages", "Flags what needs attention"]),
]
for x, v, name, mid, price, pts in cards:
    s.rect(x, 170, 510, 400, v, rx=18, sw=2)
    s.text(x + 34, 222, name, 30, col=INK, weight="700")
    s.text(x + 34, 254, mid, 17, mono=True, col=INK)
    s.text(x + 34, 292, price, 19, col=INK, weight="600")
    s.text(x + 34, 316, "Same price as 5.5", 15)
    for i, p in enumerate(pts):
        s.text(x + 34, 372 + i * 44, "✓  " + p, 19, col=INK)
s.write("claude-opus-sonnet-5-6-cover.svg")

# 2. Before you switch: the API changes, grouped by which model they apply to.
s = Svg(1200, 600, "Before you switch to Claude Opus 5.6 or Sonnet 5.6: the API changes to check")
s.text(600, 50, "Before you switch: what to check in your code", 26, "middle", col=INK, weight="700")
s.rect(40, 80, 740, 490, "amber", rx=14)
s.text(64, 116, "Both models", 20, col=AMBER, weight="700")
rows = [
    ("Preserved thinking", "Edited history + thinking sent back → error"),
    ("Thinking always on", "disabled / between_tools → error"),
    ("Default effort", "Medium (Sonnet 5.5 was High)"),
    ("Thinking summaries", "Arrive when each block ends, not streamed"),
    ("Structured outputs", "Rare no-match: 200 with a new stop_reason"),
    ("Safeguards", "Wider; opt-in fallback model (beta)"),
    ("Data retention", "Opus 5.6 is a Covered Model"),
]
for i, (a, b) in enumerate(rows):
    y = 160 + i * 56
    s.rect(64, y - 26, 692, 44, "", rx=8)
    s.text(80, y + 2, a, 16, col=INK, weight="600")
    s.text(300, y + 2, b, 15)
s.rect(810, 80, 350, 220, "purple", rx=14)
s.text(834, 116, "Opus 5.6 only", 20, col=PURPLE, weight="700")
s.text(834, 156, "Fast mode: coming soon", 16, col=INK, weight="600")
s.text(834, 184, "Remove the speed parameter", 15)
s.text(834, 206, "or the request returns an error.", 15)
s.text(834, 240, "Need fast mode today?", 15)
s.text(834, 262, "Stay on Opus 5.5 for that route.", 15)
s.rect(810, 320, 350, 250, "green", rx=14)
s.text(834, 356, "Upgrade with Claude Code", 20, col=GREEN, weight="700")
s.text(834, 396, "/claude-api migrate", 17, mono=True, col=INK)
s.text(834, 422, "updates models, prompts, settings", 14)
s.text(834, 466, "/claude-api", 17, mono=True, col=INK)
s.text(834, 490, "preserved-thinking-migration", 17, mono=True, col=INK)
s.text(834, 516, "finds history edits that now fail", 14)
s.write("claude-5-6-before-you-switch.svg")
print("diagrams written")
