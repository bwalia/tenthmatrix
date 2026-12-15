// View-model for the archive sidebar and archive pages: localised period
// labels + hrefs over the pure helpers in src/lib/archive.mjs. No I/O.
import { buildArchiveTree, recentWeeks } from '@/lib/archive.mjs';
import { archiveHref } from '@/lib/contentIndex';

// Labels are always day-month-year ("Week of 14 Dec 2026", "December 2026")
// in every locale — the order is pinned, only the month NAMES are localised
// (CLDR stand-alone names via Intl). Days and years stay ASCII digits.
const fmtLocale = (locale) => (locale === 'en' ? 'en-GB' : locale);
const utc = (y, m = 1, d = 1) => new Date(Date.UTC(Number(y), Number(m) - 1, Number(d)));

export function dateLabels(locale) {
  const loc = fmtLocale(locale);
  const longMonth = new Intl.DateTimeFormat(loc, { month: 'long', timeZone: 'UTC' });
  const shortMonth = new Intl.DateTimeFormat(loc, { month: 'short', timeZone: 'UTC' });
  const parts = (ymd) => ymd.split('-').map(Number);
  const month = (y, m) => longMonth.format(utc(y, m));
  return {
    month,
    monthYear: (y, m) => `${month(y, m)} ${Number(y)}`,
    shortDay: (ymd) => {
      const [y, m, d] = parts(ymd);
      return `${d} ${shortMonth.format(utc(y, m, d))} ${y}`;
    },
    longDay: (ymd) => {
      const [y, m, d] = parts(ymd);
      return `${d} ${month(y, m)} ${y}`;
    },
  };
}

/**
 * Sidebar archive tree with labels and links.
 * active: { year?, month?, week? } highlights a period; expandYear opens a year.
 */
export function archiveView(type, locale, posts, { active = {}, expandYear, now } = {}) {
  const L = dateLabels(locale);
  const tree = buildArchiveTree(posts, { now });
  const { thisWeek, thisMonth } = tree;
  const open = expandYear || active.year || tree.years[0]?.year;
  return {
    thisWeek: {
      label: L.shortDay(thisWeek.start),
      count: thisWeek.count,
      href: thisWeek.count ? archiveHref(type, locale, { week: thisWeek.start }) : null,
      active: active.week === thisWeek.start,
    },
    thisMonth: {
      label: L.monthYear(thisMonth.year, thisMonth.month),
      count: thisMonth.count,
      href: thisMonth.count ? archiveHref(type, locale, { year: thisMonth.year, month: thisMonth.month }) : null,
      active: active.year === thisMonth.year && active.month === thisMonth.month && !active.week,
    },
    years: tree.years.map((y) => ({
      year: y.year,
      count: y.count,
      href: archiveHref(type, locale, { year: y.year }),
      open: y.year === open,
      active: active.year === y.year && !active.month && !active.week,
      months: y.months.map((m) => ({
        key: `${y.year}-${m.month}`,
        label: L.month(y.year, m.month),
        count: m.count,
        href: archiveHref(type, locale, { year: y.year, month: m.month }),
        active: active.year === y.year && active.month === m.month && !active.week,
      })),
    })),
  };
}

/** Recent weeks with labels and links. */
export function recentWeeksView(type, locale, posts, { n = 4, active } = {}) {
  const L = dateLabels(locale);
  return recentWeeks(posts, n).map((w) => ({
    start: w.start,
    label: L.shortDay(w.start),
    count: w.count,
    href: archiveHref(type, locale, { week: w.start }),
    active: active === w.start,
  }));
}
