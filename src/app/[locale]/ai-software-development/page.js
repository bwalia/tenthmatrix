import { notFound } from 'next/navigation';
import { setRequestLocale } from 'next-intl/server';
import { Hero, Section, CTA } from '@/app/components';
import { loadPage, pageMetadata, localeParams } from '@/app/components/sections/meta';
import { heroActions } from '@/app/components/sections/ActionLink';
import { localeHref } from '@/app/components/sections/links';
import StatsBand from '@/app/components/sections/StatsBand';
import FeatureGrid from '@/app/components/sections/FeatureGrid';
import ComparisonTable from '@/app/components/sections/ComparisonTable';
import FaqAccordion from '@/app/components/sections/FaqAccordion';
import ColumnChart from '@/app/components/charts/ColumnChart';
import BarList from '@/app/components/charts/BarList';
import Pipeline from '@/app/components/charts/Pipeline';
import { metrics, headlineFigures, fill, intlLocale } from '@/lib/deliveryMetrics';
import s from './page.module.scss';

export const dynamic = 'force-static';

const FILE = 'ai-software-development.json';
const ROUTE = '/ai-software-development';

export function generateStaticParams() {
  return localeParams();
}

export async function generateMetadata({ params }) {
  const { locale } = await params;
  return pageMetadata({ locale, route: ROUTE, data: await loadPage(FILE, locale) });
}

/**
 * AI-accelerated software development: the team model (lead engineer,
 * parallel coding agents, QA agent, Ring Promoter gates) backed by our own
 * delivery data. Figures come from src/lib/delivery-metrics.json,
 * written by scripts/metrics/collect-delivery-metrics.py (aggregates only).
 */
export default async function AiSoftwareDevelopmentPage({ params }) {
  const { locale } = await params;
  setRequestLocale(locale);
  const data = await loadPage(FILE, locale);
  if (!data) notFound();
  const { header: h, stats, team, pipeline, charts: c, benchmark: b, benefits, faq, cta } = data;
  const fig = headlineFigures(locale);
  const series = [
    { key: 'ai', label: c.aiLabel, slot: 1 },
    { key: 'people', label: c.peopleLabel, slot: 2 },
  ];
  const day = (iso, opts) => new Intl.DateTimeFormat(intlLocale(locale), { timeZone: 'UTC', ...opts }).format(new Date(`${iso}T00:00:00Z`));

  const hours = metrics.commits.by_hour_utc.map((r) => ({
    label: `${String(r.hour).padStart(2, '0')}:00`,
    short: String(r.hour).padStart(2, '0'),
    values: { ai: r.ai, people: r.people },
  }));
  const weekly = metrics.commits.weekly.map((r) => ({
    label: day(r.week, { day: 'numeric', month: 'short', year: 'numeric' }),
    short: day(r.week, { day: 'numeric', month: 'short' }),
    values: { ai: r.ai, people: r.people },
  }));
  const lead = metrics.pull_requests.lead_time_buckets.map((r, i) => ({ label: c.lead.buckets[i] || r.bucket, value: r.prs, tone: i < 2 ? undefined : 'muted' }));
  const ci = [
    { label: c.ci.labels.passed, value: metrics.ci.passed },
    { label: c.ci.labels.failed, value: metrics.ci.failed_and_stopped, tone: 'alt' },
    { label: c.ci.labels.cancelled, value: metrics.ci.cancelled, tone: 'muted' },
  ];
  const source = fill(c.sourceNote, {
    repos: metrics.repositories,
    capped: metrics.capped_repositories,
    start: day(metrics.window.start, { dateStyle: 'long' }),
    end: day(metrics.window.end, { dateStyle: 'long' }),
  });

  return (
    <>
      <Hero
        eyebrow={h.eyebrow}
        title={h.title}
        lede={h.subtitle}
        meta={h.meta}
        art
        actions={heroActions(h.cta.map((a) => ({ label: a.label, href: a.link })), locale)}
      />

      <Section id="numbers" title={stats.title} lede={stats.intro} tone="sunken">
        <StatsBand stats={stats.items.map((it) => ({ label: it.label, value: fig[it.key] }))} />
      </Section>

      <Section id="team" title={team.title} lede={team.intro}>
        <FeatureGrid items={team.items} locale={locale} columns={4} />
      </Section>

      <Section id="pipeline" title={pipeline.title} lede={pipeline.intro} tone="sunken" width="wide">
        <Pipeline
          steps={pipeline.steps}
          loop={pipeline.loop}
          rings={pipeline.rings}
          ringsLabel={pipeline.ringsLabel}
          gateLabel={pipeline.gateLabel}
        />
      </Section>

      <Section id="charts" title={c.title} lede={c.intro} width="wide">
        <div className={s.charts}>
          <article className={s.card}>
            <h3>{c.hours.title}</h3>
            <p className={s.caption}>{c.hours.caption}</p>
            <ColumnChart
              data={hours}
              series={series}
              tickEvery={3}
              xLabel={c.hours.xLabel}
              title={c.hours.title}
              column={c.hours.column}
              tableLabel={c.tableLabel}
              totalLabel={c.totalLabel}
              locale={locale}
            />
          </article>
          <article className={s.card}>
            <h3>{c.weekly.title}</h3>
            <p className={s.caption}>{c.weekly.caption}</p>
            <ColumnChart
              data={weekly}
              series={series}
              tickEvery={2}
              title={c.weekly.title}
              column={c.weekly.column}
              tableLabel={c.tableLabel}
              totalLabel={c.totalLabel}
              locale={locale}
            />
          </article>
          <article className={s.card}>
            <h3>{c.lead.title}</h3>
            <p className={s.caption}>{c.lead.caption}</p>
            <BarList data={lead} seriesLabel={c.lead.series} column={c.lead.column} tableLabel={c.tableLabel} title={c.lead.title} locale={locale} />
          </article>
          <article className={s.card}>
            <h3>{c.ci.title}</h3>
            <p className={s.caption}>{c.ci.caption}</p>
            <BarList data={ci} seriesLabel={c.ci.series} column={c.ci.column} tableLabel={c.tableLabel} title={c.ci.title} locale={locale} />
          </article>
        </div>
        <p className={s.source}>{source}</p>
      </Section>

      <Section id="benchmark" title={b.title} lede={b.intro} tone="sunken">
        <ComparisonTable
          columns={b.columns}
          rows={b.rows.map((r) => ({ ...r, us: fill(r.us, fig) }))}
          highlight="us"
          caption={b.caption}
        />
      </Section>

      <Section id="benefits" title={benefits.title}>
        <FeatureGrid items={benefits.items} locale={locale} columns={4} />
      </Section>

      <Section id="faq" title={faq.title} tone="sunken" width="narrow">
        <FaqAccordion items={faq.items} />
      </Section>

      <CTA
        id="cta"
        title={cta.title}
        body={cta.description}
        primary={{ label: cta.button, href: localeHref(cta.link, locale) }}
        secondary={{ label: cta.secondary.label, href: localeHref(cta.secondary.link, locale) }}
      />
    </>
  );
}
