// Relative import (not '@/'): tests/archive.test.mjs loads this file in plain Node.
import { stripHtml } from '../utils/text.js';

const ENTITIES = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#39;': "'", '&nbsp;': ' ', '&rsquo;': '’', '&lsquo;': '‘', '&ldquo;': '“', '&rdquo;': '”', '&mdash;': '—', '&ndash;': '–', '&hellip;': '…' };
const decode = (s) => s.replace(/&[a-z#0-9]+;/gi, (e) => ENTITIES[e] ?? e);

export function slugify(text = '') {
  return (
    decode(String(text))
      .toLowerCase()
      .normalize('NFKD')
      .replace(/[̀-ͯ]/g, '')
      .replace(/[^\p{L}\p{N}]+/gu, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 64) || 'section'
  );
}

/**
 * Server-side pass over trusted article HTML: gives every <h2>/<h3> a stable
 * id (keeps existing ones) and returns the heading outline for the TOC, so the
 * table of contents and anchor targets exist in the prerendered HTML.
 * Also demotes stray <h1> in content to <h2> (the page owns the only h1).
 */
export function prepareArticleHtml(html = '') {
  const headings = [];
  let out = String(html || '').replace(/<h1(\s[^>]*)?>([\s\S]*?)<\/h1>/gi, '<h2$1>$2</h2>');
  // Ids already in the HTML are reserved first, so a generated id never
  // duplicates one that appears later in the document.
  const used = new Set([...out.matchAll(/\sid\s*=\s*["']([^"']+)["']/gi)].map((m) => m[1]));
  out = out.replace(/<h([23])(\s[^>]*)?>([\s\S]*?)<\/h\1>/gi, (match, level, attrs = '', inner) => {
    const text = decode(stripHtml(inner)).trim();
    if (!text) return match;
    const existing = attrs.match(/\sid\s*=\s*["']([^"']+)["']/i);
    let id = existing ? existing[1] : slugify(text);
    if (!existing) {
      let n = 2;
      const baseId = id;
      while (used.has(id)) id = `${baseId}-${n++}`;
    }
    used.add(id);
    headings.push({ id, text, level: Number(level) });
    return existing ? match : `<h${level} id="${id}"${attrs}>${inner}</h${level}>`;
  });
  return { html: out, headings };
}

/**
 * Same pass for typed body blocks (insights): every h2/h3 block gets a stable
 * id (existing ids kept; generated ones de-duplicated with -2, -3, …) and the
 * outline comes back for the TOC.
 */
export function prepareHeadingBlocks(blocks = []) {
  const list = Array.isArray(blocks) ? blocks : [];
  const used = new Set(list.filter((b) => (b?.type === 'h2' || b?.type === 'h3') && b.id).map((b) => b.id));
  const headings = [];
  const out = list.map((b) => {
    if (!b || (b.type !== 'h2' && b.type !== 'h3')) return b;
    const text = String(b.text || '').trim();
    if (!text) return b;
    let id = b.id;
    if (!id) {
      const baseId = slugify(text);
      id = baseId;
      let n = 2;
      while (used.has(id)) id = `${baseId}-${n++}`;
      used.add(id);
    }
    headings.push({ id, text, level: b.type === 'h3' ? 3 : 2 });
    return id === b.id ? b : { ...b, id };
  });
  return { blocks: out, headings };
}
