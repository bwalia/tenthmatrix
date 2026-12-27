/**
 * public/sitemap.xml for https://www.tenthmatrix.com (prebuild step 2).
 *
 * Static routes × 13 locales, then every committed blog, article, insight and
 * blog pagination page. Fixture slugs (`__sample__`) are skipped. Routes are
 * added here as they are built — never list a URL that 404s.
 *
 * Pages still copied from www.workstation.co.uk (src/lib/seoCanonical.json,
 * generated from migration/manifest.json) canonicalise to Workstation and are
 * left out in every locale — a sitemap must only list canonical URLs.
 */
import fs from 'fs';
import path from 'path';
import { archivePeriods, archivePageCount, datedPosts } from '../src/lib/archive.mjs';

const BASE_URL = (process.env.SITE_URL || 'https://www.tenthmatrix.com').replace(/\/$/, '');
const LOCALES = ['en', 'es', 'fr', 'nl', 'hi', 'th', 'zh', 'ar', 'bn', 'pt', 'ru', 'ur', 'pa'];
const isSample = (slug = '') => /^__.*__$/.test(String(slug));
const canonicalisedAway = new Set(
  Object.keys(JSON.parse(fs.readFileSync(path.join(process.cwd(), 'src/lib/seoCanonical.json'), 'utf-8')).entries)
);

const corePages = {
  '': { changefreq: 'daily', priority: '1.0' },
  'technical-notes': { changefreq: 'weekly', priority: '0.8' },
  'docs/blogs': { changefreq: 'daily', priority: '0.8' },
  insights: { changefreq: 'weekly', priority: '0.8' },
  'contact-us': { changefreq: 'monthly', priority: '0.7' },
  'outsource-ai-development': { changefreq: 'monthly', priority: '0.9' },
  'ai-software-development': { changefreq: 'weekly', priority: '0.9' },
  'why-tenthmatrix-agents': { changefreq: 'monthly', priority: '0.8' },
  'start-a-project': { changefreq: 'monthly', priority: '0.8' },
};
// Every other static route under src/app/[locale] (no [dynamic] segment).
// noindex/utility routes are left out; legal pages get a low priority.
// Redirect-only routes (e.g. wsl-proxy → proxy10x) are left out too.
const EXCLUDE = new Set(['brand', 'search', 'terms-of-service/privacy-policy', 'wsl-proxy', 'stories']);
const LEGAL = /^(privacy-policy|cookie-policy|terms-of-service|refund-policy|accessibility-statement|data-deletion|sitemap-page)$/;
function discoverRoutes(dir, base = '') {
  const out = [];
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!e.isDirectory() || e.name.startsWith('[') || e.name.startsWith('(') || e.name.startsWith('_')) continue;
    const rel = base ? `${base}/${e.name}` : e.name;
    if (fs.existsSync(path.join(dir, e.name, 'page.js'))) out.push(rel);
    out.push(...discoverRoutes(path.join(dir, e.name), rel));
  }
  return out;
}
const staticPages = [
  ...Object.entries(corePages).map(([p, meta]) => ({ path: p, ...meta })),
  ...discoverRoutes(path.join(process.cwd(), 'src/app/[locale]'))
    .filter((p) => !(p in corePages) && !EXCLUDE.has(p))
    .sort()
    .map((p) => (LEGAL.test(p) ? { path: p, changefreq: 'yearly', priority: '0.3' } : { path: p, changefreq: 'monthly', priority: '0.7' })),
];

const data = (...p) => path.join(process.cwd(), 'src/app/data', ...p);
const readJson = (file) => {
  try {
    return JSON.parse(fs.readFileSync(file, 'utf-8'));
  } catch {
    return null;
  }
};
const listJson = (dir) => (fs.existsSync(dir) ? fs.readdirSync(dir).filter((f) => f.endsWith('.json')) : []);

function generateSitemap() {
  const today = new Date().toISOString().split('T')[0];
  const urls = [];
  let skipped = 0;
  const push = (p, changefreq, priority, lastmod = today) => {
    if (canonicalisedAway.has(`/${p}`)) {
      skipped += LOCALES.length;
      return;
    }
    for (const locale of LOCALES) {
      // Trailing slash: prod is the S3 static export (trailingSlash: true), where
      // /path answers 302 → /path/. List the URL that answers 200 directly.
      urls.push({ loc: `${BASE_URL}/${locale}${p ? `/${p}` : ''}/`, lastmod, changefreq, priority });
    }
  };

  for (const page of staticPages) push(page.path, page.changefreq, page.priority);

  for (const file of listJson(data('blogs'))) {
    const slug = file.replace(/\.json$/, '');
    if (isSample(slug)) continue;
    const blog = readJson(data('blogs', file));
    const lastmod = String(blog?.updated_at || blog?.published_date || today).slice(0, 10);
    push(`docs/blogs/${slug}`, 'monthly', '0.6', /^\d{4}-\d{2}-\d{2}$/.test(lastmod) ? lastmod : today);
  }

  for (const article of readJson(data('en', 'articles.json'))?.data?.content || []) {
    if (!article?.code || isSample(article.code)) continue;
    push(`technical-notes/${article.code}`, 'monthly', '0.6');
  }

  for (const file of listJson(data('en', 'insights', 'articles'))) {
    const slug = readJson(data('en', 'insights', 'articles', file))?.slug || file.replace(/\.json$/, '');
    if (isSample(slug)) continue;
    push(`insights/${slug}`, 'monthly', '0.6');
  }

  // Case studies: one page per AI & automation case in our-work.json.
  for (const c of readJson(data('en', 'our-work.json'))?.cases || []) {
    if (c?.slug) push(`our-work/${c.slug}`, 'monthly', '0.7');
  }

  // Solution pages: one per problem area in solutions.json.
  for (const slug of readJson(data('en', 'solutions.json'))?.slugs || []) push(`solutions/${slug}`, 'monthly', '0.8');

  // Archive pages (blog sidebar standard): /archive itself is a discovered
  // static route; add every year, month, week and "all posts" page that has
  // posts. Dates are read the same way as src/lib/contentIndex.js.
  const archiveDates = {
    'docs/blogs': listJson(data('blogs'))
      .filter((f) => !isSample(f.replace(/\.json$/, '')))
      .map((f) => readJson(data('blogs', f)))
      .map((b) => b?.published_date || b?.created_at),
    'technical-notes': (readJson(data('en', 'articles.json'))?.data?.content || [])
      .filter((a) => a?.code && !isSample(a.code))
      .map((a) => (Number(a.publish_date) > 0 ? Number(a.publish_date) : a.published_date)),
    insights: listJson(data('en', 'insights', 'articles'))
      .map((f) => readJson(data('en', 'insights', 'articles', f)))
      .filter((i) => i?.slug && !isSample(i.slug))
      .map((i) => i.published_iso),
  };
  for (const [base, dates] of Object.entries(archiveDates)) {
    const posts = dates.map((date, i) => ({ href: String(i), date }));
    const { years, months, weeks } = archivePeriods(posts);
    for (const y of years) push(`${base}/archive/${y}`, 'weekly', '0.4');
    for (const m of months) push(`${base}/archive/${m.year}/${m.month}`, 'monthly', '0.3');
    for (const w of weeks) push(`${base}/archive/week/${w}`, 'monthly', '0.3');
    const pages = archivePageCount(datedPosts(posts).length);
    for (let i = 2; i <= pages; i++) push(`${base}/archive/page/${i}`, 'weekly', '0.3');
  }

  const pageCount = listJson(data('pages')).filter((f) => f.startsWith('page-')).length;
  for (let i = 2; i <= pageCount; i++) push(`docs/blogs/page/${i}`, 'weekly', '0.4');

  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${urls
  .map(
    (u) => `  <url>
    <loc>${u.loc}</loc>
    <lastmod>${u.lastmod}</lastmod>
    <changefreq>${u.changefreq}</changefreq>
    <priority>${u.priority}</priority>
  </url>`
  )
  .join('\n')}
</urlset>
`;

  const outPath = path.join(process.cwd(), 'public/sitemap.xml');
  fs.writeFileSync(outPath, xml);
  console.log(`🗺️  Generated ${path.relative(process.cwd(), outPath)} with ${urls.length} URLs (${skipped} Workstation-canonical URLs excluded).`);
}

generateSitemap();
