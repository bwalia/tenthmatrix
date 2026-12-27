import Link from 'next/link';
import { getTranslations } from 'next-intl/server';
import { ArrowRight } from 'lucide-react';
import { loadTypePosts, archiveHref } from '@/lib/contentIndex';
import { relatedPosts, toDay } from '@/lib/archive.mjs';
import { relatedSitePages } from '@/lib/relatedPages';
import { archiveView, recentWeeksView } from './archiveView';
import BlogArchive from './BlogArchive';
import RecentWeeks from './RecentWeeks';
import RelatedLinks from './RelatedLinks';
import s from './BlogSidebar.module.scss';

/**
 * Blog Archive + Recent Weeks for a content type, labelled for the locale.
 * Shared by the detail-page sidebar and the archive pages.
 * active: { year?, month?, week? } — the period to highlight / expand.
 */
export async function ArchiveSections({ type, locale, posts, active = {}, idBase = 'tm-archive', current = 'true' }) {
  const t = await getTranslations({ locale });
  const count = (n) => t('archive.postCount', { count: n });
  const view = archiveView(type, locale, posts, { active });
  const labelled = {
    thisWeek: { ...view.thisWeek, label: t('archive.weekOf', { date: view.thisWeek.label }), countLabel: count(view.thisWeek.count) },
    thisMonth: { ...view.thisMonth, countLabel: count(view.thisMonth.count) },
    years: view.years.map((y) => ({
      ...y,
      countLabel: count(y.count),
      toggleLabel: t('archive.toggleYear', { year: y.year }),
      months: y.months.map((m) => ({ ...m, countLabel: count(m.count) })),
    })),
  };
  const weeks = recentWeeksView(type, locale, posts, { active: active.week }).map((w) => ({
    ...w,
    label: t('archive.weekOf', { date: w.label }),
    countLabel: count(w.count),
  }));
  return (
    <>
      <BlogArchive
        idBase={idBase}
        title={t(`archive.types.${type}`)}
        view={labelled}
        labels={{ thisWeek: t('archive.thisWeek'), thisMonth: t('archive.thisMonth') }}
        current={current}
      />
      <RecentWeeks idBase={idBase} title={t('archive.recentWeeks')} weeks={weeks} current={current} />
    </>
  );
}

/**
 * Sections 2–5 of the blog sidebar for a detail page (ArticleLayout renders
 * section 1, On this page, above them): Blog Archive, Recent Weeks, the full
 * archive link and Related Links.
 *
 * props: type ('blog' | 'notes' | 'insights'), locale, currentKey (slug/code),
 *        fallback { title, date, tags, keywords } when the post isn't in the index yet.
 */
export default async function BlogSidebar({ type, locale, currentKey, fallback = {} }) {
  const t = await getTranslations({ locale });
  const posts = await loadTypePosts(type, locale);
  const current = posts.find((p) => p.key === currentKey) || { key: currentKey, href: null, ...fallback };
  const day = toDay(current.date);
  const active = day ? { year: day.slice(0, 4), month: day.slice(5, 7) } : {};
  const related = relatedPosts(current, posts, 5);
  const pages = await relatedSitePages(current, locale, 2);

  return (
    <>
      <ArchiveSections type={type} locale={locale} posts={posts} active={active} idBase={`tm-${type}-archive`} />
      <div className={s.section}>
        <Link href={archiveHref(type, locale)} prefetch={false} className={s.fullArchive}>
          <span>{t('archive.viewFull')}</span>
          <ArrowRight aria-hidden="true" size={16} strokeWidth={2} />
        </Link>
      </div>
      <RelatedLinks idBase={`tm-${type}`} title={t('archive.related')} posts={related} pages={pages} />
    </>
  );
}
