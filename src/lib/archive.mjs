/**
 * Pure helpers for the blog sidebar standard: archive tree, recent weeks,
 * related posts and archive filters. No I/O, no framework imports, so the
 * route handlers, scripts/generateSitemap.mjs and tests/archive.test.mjs all
 * share it.
 *
 * A "post" here is the normalised shape built by src/lib/contentIndex.js:
 *   { key, title, href, date: 'YYYY-MM-DD', tags: ['tag-slug', …], keywords: ['…'] }
 *
 * Every date is a UTC calendar day and weeks start on Monday (UTC), so a
 * post lands in the same week/month on every server and in the static export.
 */

const DAY_MS = 86400000;
const pad = (n) => String(n).padStart(2, '0');

/** Any date-ish value (Date, ISO string, 'YYYY-MM-DD', unix seconds/ms) → 'YYYY-MM-DD' (UTC) or null. */
export function toDay(value) {
  if (value == null || value === '') return null;
  let d;
  if (value instanceof Date) d = value;
  else if (typeof value === 'number' || /^\d+$/.test(String(value))) {
    const n = Number(value);
    d = new Date(n < 1e12 ? n * 1000 : n);
  } else if (/^\d{4}-\d{2}-\d{2}$/.test(String(value))) d = new Date(`${value}T00:00:00Z`);
  else d = new Date(String(value).replace(' ', 'T'));
  if (Number.isNaN(d.getTime())) return null;
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
}

const dayToDate = (day) => new Date(`${day}T00:00:00Z`);

/** Monday (UTC) of the week containing `value` → 'YYYY-MM-DD' or null. */
export function weekStart(value) {
  const day = toDay(value);
  if (!day) return null;
  const d = dayToDate(day);
  const offset = (d.getUTCDay() + 6) % 7; // Mon=0 … Sun=6
  return toDay(new Date(d.getTime() - offset * DAY_MS));
}

/** True when `week` is a 'YYYY-MM-DD' Monday. */
export function isWeekStart(week) {
  return /^\d{4}-\d{2}-\d{2}$/.test(String(week)) && weekStart(week) === week;
}

const yearOf = (day) => day.slice(0, 4);
const monthOf = (day) => day.slice(5, 7);

/** Posts with a usable date, newest first (stable for equal days). */
export function datedPosts(posts = []) {
  return posts
    .filter((p) => p && p.href && toDay(p.date))
    .map((p) => ({ ...p, date: toDay(p.date) }))
    .sort((a, b) => (a.date === b.date ? 0 : a.date < b.date ? 1 : -1));
}

/**
 * Archive tree for the sidebar.
 *   { thisWeek: { start, count }, thisMonth: { year, month, count },
 *     years: [{ year, count, months: [{ month, count }] }] }  (desc; only periods with posts)
 */
export function buildArchiveTree(posts = [], { now = new Date() } = {}) {
  const list = datedPosts(posts);
  const today = toDay(now);
  const currentWeek = weekStart(today);
  const years = new Map();
  let weekCount = 0;
  let monthCount = 0;
  for (const p of list) {
    const y = yearOf(p.date);
    const m = monthOf(p.date);
    if (!years.has(y)) years.set(y, { year: y, count: 0, months: new Map() });
    const entry = years.get(y);
    entry.count += 1;
    entry.months.set(m, (entry.months.get(m) || 0) + 1);
    if (weekStart(p.date) === currentWeek) weekCount += 1;
    if (p.date.slice(0, 7) === today.slice(0, 7)) monthCount += 1;
  }
  return {
    thisWeek: { start: currentWeek, count: weekCount },
    thisMonth: { year: yearOf(today), month: monthOf(today), count: monthCount },
    years: [...years.values()]
      .sort((a, b) => (a.year < b.year ? 1 : -1))
      .map((y) => ({
        year: y.year,
        count: y.count,
        months: [...y.months.entries()]
          .sort(([a], [b]) => (a < b ? 1 : -1))
          .map(([month, count]) => ({ month, count })),
      })),
  };
}

/** The last `n` Monday-start weeks that contain posts → [{ start, count }] (newest first). */
export function recentWeeks(posts = [], n = 4) {
  const counts = new Map();
  for (const p of datedPosts(posts)) {
    const w = weekStart(p.date);
    counts.set(w, (counts.get(w) || 0) + 1);
  }
  return [...counts.entries()]
    .sort(([a], [b]) => (a < b ? 1 : -1))
    .slice(0, n)
    .map(([start, count]) => ({ start, count }));
}

/** Posts matching { year?, month?, week? } (newest first). */
export function filterPosts(posts = [], { year, month, week } = {}) {
  return datedPosts(posts).filter((p) => {
    if (week) return weekStart(p.date) === week;
    if (year && yearOf(p.date) !== String(year)) return false;
    if (month && monthOf(p.date) !== pad(Number(month))) return false;
    return true;
  });
}

/** Every archive period that has posts → { years: ['2026'], months: [{year, month}], weeks: ['2026-12-14'] }. */
export function archivePeriods(posts = []) {
  const tree = buildArchiveTree(posts);
  const weeks = [...new Set(datedPosts(posts).map((p) => weekStart(p.date)))];
  return {
    years: tree.years.map((y) => y.year),
    months: tree.years.flatMap((y) => y.months.map((m) => ({ year: y.year, month: m.month }))),
    weeks,
  };
}

/** Number of pages for the paginated "all posts" archive view. */
export const ARCHIVE_PAGE_SIZE = 20;
export function archivePageCount(total, size = ARCHIVE_PAGE_SIZE) {
  return Math.max(1, Math.ceil(total / size));
}

// ---------------------------------------------------------------------------
// Related posts

/** Tag/keyword normaliser shared by posts and the internal-pages map: 'AI Agents' → 'ai-agents'. */
export function tagSlug(value) {
  return String(value || '')
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .replace(/[^\p{L}\p{N}]+/gu, '-')
    .replace(/^-+|-+$/g, '');
}

const STOPWORDS = new Set(
  (
    'the and for with from into your you our are was were has have had not but how what why when where which who ' +
    'this that these those than then them they their there its it’s about over under more most less very can will ' +
    'just only also all any each every one two new use using used via per out off get got make made vs versus ' +
    'guide part step steps way ways why tips best'
  ).split(' ')
);

/** Meaningful title tokens (lowercase, ≥3 chars, no stopwords). */
export function titleTokens(title = '') {
  return [
    ...new Set(
      String(title)
        .toLowerCase()
        .split(/[^\p{L}\p{N}]+/u)
        .filter((w) => w.length >= 3 && !STOPWORDS.has(w) && !/^\d+$/.test(w))
    ),
  ];
}

const tagSet = (p) => new Set([...(p.tags || []), ...(p.keywords || [])].map(tagSlug).filter(Boolean));

/**
 * Up to `n` posts related to `current`: shared tags/keywords ×3, shared title
 * tokens ×1, newer first on ties. Posts scoring 0 are dropped; the current
 * post (same href or key) is excluded.
 */
export function relatedPosts(current, posts = [], n = 5) {
  if (!current) return [];
  const tags = tagSet(current);
  const tokens = new Set(titleTokens(current.title));
  return withDays(posts)
    .filter((p) => p && p.href !== current.href && (current.key == null || p.key !== current.key))
    .map((p) => {
      let score = 0;
      for (const t of tagSet(p)) if (tags.has(t)) score += 3;
      for (const w of titleTokens(p.title)) if (tokens.has(w)) score += 1;
      return { post: p, score };
    })
    .filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score || String(b.post.date || '').localeCompare(String(a.post.date || '')))
    .slice(0, n)
    .map((x) => x.post);
}

// Undated posts can still be related; keep them (after dated ones on ties).
function withDays(posts) {
  return posts.filter((p) => p && p.href).map((p) => ({ ...p, date: toDay(p.date) || '' }));
}

/**
 * Internal site pages relevant to `current` from a keyword → page map
 * ([{ href, keywords: ['proxy10x', …], label? }]). A page matches when one of
 * its keywords is a post tag/keyword, or appears as a whole phrase in the title.
 */
export function relatedPages(current, pages = [], n = 2) {
  if (!current) return [];
  const tags = tagSet(current);
  const title = `-${tagSlug(current.title)}-`;
  const currentPath = String(current.href || '');
  return pages
    .filter((pg) => pg?.href && !currentPath.endsWith(pg.href))
    .filter((pg) => (pg.keywords || []).map(tagSlug).some((k) => k && (tags.has(k) || title.includes(`-${k}-`))))
    .slice(0, n);
}
