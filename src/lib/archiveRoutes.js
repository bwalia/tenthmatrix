/**
 * Shared route logic for the archive pages of each content type:
 *   /{locale}{base}/archive                   all posts (page 1)
 *   /{locale}{base}/archive/page/{n}          all posts, page n
 *   /{locale}{base}/archive/{yyyy}            year
 *   /{locale}{base}/archive/{yyyy}/{mm}       month
 *   /{locale}{base}/archive/week/{yyyy-mm-dd} week starting that Monday
 *
 * Path-based so every filtered view is a real, crawlable page — the S3 static
 * export has no server to read a query string. The route files stay thin:
 * they re-export these and set their own segment config.
 */
import { getTranslations } from 'next-intl/server';
import { loadTypePosts, archiveHref, CONTENT_TYPES } from '@/lib/contentIndex';
import { archivePeriods, archivePageCount, datedPosts, filterPosts, isWeekStart } from '@/lib/archive.mjs';
import { STATIC_EXPORT } from '@/lib/staticSlugs';
import { seoAlternates } from '@/lib/seoCanonical';
import { dateLabels } from '@/app/components/blog/archiveView';

/**
 * Parse + validate route params → filter, or null when the period is
 * malformed or has no posts (the page then 404s).
 */
export function parseArchiveParams(posts, kind, params = {}) {
  if (kind === 'all') return { page: 1 };
  if (kind === 'page') {
    const page = Number(params.page);
    const pages = archivePageCount(datedPosts(posts).length);
    return Number.isInteger(page) && page >= 2 && page <= pages && String(page) === params.page ? { page } : null;
  }
  if (kind === 'week') {
    if (!isWeekStart(params.week)) return null;
    return filterPosts(posts, { week: params.week }).length ? { week: params.week } : null;
  }
  if (!/^\d{4}$/.test(params.year || '')) return null;
  if (kind === 'month' && !/^(0[1-9]|1[0-2])$/.test(params.month || '')) return null;
  const filter = kind === 'month' ? { year: params.year, month: params.month } : { year: params.year };
  return filterPosts(posts, filter).length ? filter : null;
}

/**
 * generateStaticParams for one archive route kind. Blog routes follow the
 * blog detail pages: enumerated for the static export, on-demand ISR on k3s.
 * Notes and insights are always prerendered (their data is committed JSON).
 */
export function archiveStaticParams(type, kind) {
  return async function generateStaticParams() {
    if (type === 'blog' && !STATIC_EXPORT) return [];
    const posts = await loadTypePosts(type, 'en');
    const { years, months, weeks } = archivePeriods(posts);
    if (kind === 'year') return years.map((year) => ({ year }));
    if (kind === 'month') return months.map(({ year, month }) => ({ year, month }));
    if (kind === 'week') return weeks.map((week) => ({ week }));
    if (kind === 'page') {
      const n = archivePageCount(datedPosts(posts).length);
      return Array.from({ length: Math.max(0, n - 1) }, (_, i) => ({ page: String(i + 2) }));
    }
    return [];
  };
}

/** Localised period label for a filter: "November 2026", "2026", "Week of 14 Dec 2026". */
export async function periodLabel(locale, filter) {
  const t = await getTranslations({ locale });
  const L = dateLabels(locale);
  if (filter?.week) return t('archive.weekOf', { date: L.shortDay(filter.week) });
  if (filter?.year && filter?.month) return L.monthYear(filter.year, filter.month);
  if (filter?.year) return filter.year;
  return null;
}

export function archiveMetadata(type, kind) {
  return async function generateMetadata({ params }) {
    const p = await params;
    const { locale } = p;
    const t = await getTranslations({ locale });
    const posts = await loadTypePosts(type, locale);
    const filter = parseArchiveParams(posts, kind, p);
    if (!filter) return { title: t(`archive.types.${type}`) };
    const base = t(`archive.types.${type}`);
    const period = await periodLabel(locale, filter);
    const title = period
      ? t('archive.periodTitle', { title: base, period })
      : filter.page > 1
        ? t('archive.pageTitle', { title: base, page: filter.page })
        : base;
    const route = archiveHref(type, locale, filter).replace(`/${locale}`, '');
    return {
      title,
      description: t('archive.description', { title: t(CONTENT_TYPES[type].listKey) }),
      // New routes: self-canonical, absolute https://www.tenthmatrix.com/{locale}/… URL.
      alternates: seoAlternates(route, locale),
    };
  };
}
