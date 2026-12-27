// Delivery metrics for the /ai-software-development page and the homepage band.
// The JSON is written by scripts/metrics/collect-delivery-metrics.py (aggregates only).
import metrics from './delivery-metrics.json';

export { metrics };

/** Headline figures, formatted for the locale, keyed as the copy's stats.items and benchmark placeholders. */
/** British English for the source locale (the site's copy is en-GB). */
export const intlLocale = (locale) => (locale === 'en' ? 'en-GB' : locale);

export function headlineFigures(uiLocale) {
  const locale = intlLocale(uiLocale);
  const pc = (v) => new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 0 }).format(v / 100);
  const num = (v) => new Intl.NumberFormat(locale).format(v);
  const mins = (v) => new Intl.NumberFormat(locale, { style: 'unit', unit: 'minute', unitDisplay: 'short' }).format(Math.round(v));
  const pr = metrics.pull_requests;
  return {
    median: mins(pr.lead_time_minutes.median),
    within24h: pc(pr.merged_within_24h_pct),
    aiShare: pc(metrics.commits.ai_share_pct),
    offHours: pc(metrics.commits.outside_office_hours_pct),
    stopped: num(metrics.ci.failed_and_stopped),
    perWeek: num(pr.merged_per_week),
    ciMedian: mins(metrics.ci.median_minutes),
  };
}

/** Replace {name} placeholders in copy with values (unknown names are left as-is). */
export const fill = (text, vars) => String(text).replace(/\{(\w+)\}/g, (m, k) => (k in vars ? vars[k] : m));
