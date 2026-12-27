import Link from 'next/link';
import { notFound } from 'next/navigation';
import { getTranslations, setRequestLocale } from 'next-intl/server';
import { Breadcrumbs, Eyebrow, TagPill } from '@/app/components';
import { prettifyTag } from '@/app/utils/blogTags';
import { loadTypePosts, archiveHref, CONTENT_TYPES } from '@/lib/contentIndex';
import { ARCHIVE_PAGE_SIZE, archivePageCount, buildArchiveTree, filterPosts, recentWeeks } from '@/lib/archive.mjs';
import { parseArchiveParams, periodLabel } from '@/lib/archiveRoutes';
import { dateLabels } from './archiveView';
import { ArchiveSections } from './BlogSidebar';
import Pagination from './Pagination';
import s from './FullArchivePage.module.scss';

/**
 * The full archive of one content type: every post (paginated) or one
 * year / month / week, with year, month and week filters as plain links so
 * each filtered view is its own crawlable URL. The sidebar repeats the
 * archive tree and recent weeks with the current period highlighted.
 *
 * props: type ('blog' | 'notes' | 'insights'), kind ('all' | 'page' | 'year' | 'month' | 'week'), params (awaited route params)
 */
export default async function FullArchivePage({ type, kind, params }) {
  const { locale } = params;
  setRequestLocale(locale);
  const t = await getTranslations({ locale });
  const posts = await loadTypePosts(type, locale);
  const filter = parseArchiveParams(posts, kind, params);
  if (!filter) notFound();

  const L = dateLabels(locale);
  const base = CONTENT_TYPES[type].base;
  const title = t(`archive.types.${type}`);
  const period = await periodLabel(locale, filter);
  const matching = filterPosts(posts, filter);
  const page = filter.page || 1;
  const totalPages = kind === 'all' || kind === 'page' ? archivePageCount(matching.length) : 1;
  const shown = totalPages > 1 ? matching.slice((page - 1) * ARCHIVE_PAGE_SIZE, page * ARCHIVE_PAGE_SIZE) : matching;

  const tree = buildArchiveTree(posts);
  const yearEntry = filter.year ? tree.years.find((y) => y.year === filter.year) : null;
  const weeks = recentWeeks(posts, 4);
  if (filter.week && !weeks.some((w) => w.start === filter.week)) {
    weeks.push({ start: filter.week, count: matching.length });
  }
  const count = (n) => t('archive.postCount', { count: n });
  const isAll = !filter.year && !filter.week;
  const tagHref = (tag) => (type === 'blog' ? `/${locale}/docs/blogs/tag/${tag}` : undefined);

  return (
    <>
      <header className="tm-page-head">
        <div className="tm-page-head__inner">
          <Breadcrumbs
            label={t('common.breadcrumb')}
            items={[
              { label: t('common.home'), href: `/${locale}` },
              { label: t(CONTENT_TYPES[type].listKey), href: `/${locale}${base}` },
              ...(period || page > 1 ? [{ label: title, href: archiveHref(type, locale) }] : []),
              { label: period || (page > 1 ? t('archive.pageTitle', { title, page }) : title) },
            ]}
          />
          <Eyebrow>{title}</Eyebrow>
          <h1>{period ? t('archive.periodTitle', { title, period }) : page > 1 ? t('archive.pageTitle', { title, page }) : title}</h1>
          <p className="tm-lede">{t('archive.lede')}</p>
          <p className={s.total}>{count(matching.length)}</p>

          <div className={s.filters}>
            <nav aria-label={t('archive.filterYear')}>
              <ul className={s.pills}>
                <li>
                  <TagPill href={archiveHref(type, locale)} active={isAll} prefetch={false}>
                    {t('archive.allYears')}
                  </TagPill>
                </li>
                {tree.years.map((y) => (
                  <li key={y.year}>
                    <TagPill href={archiveHref(type, locale, { year: y.year })} active={filter.year === y.year && !filter.month} count={y.count} prefetch={false}>
                      {y.year}
                    </TagPill>
                  </li>
                ))}
              </ul>
            </nav>
            {yearEntry ? (
              <nav aria-label={t('archive.filterMonth')}>
                <ul className={s.pills}>
                  {[...yearEntry.months].reverse().map((m) => (
                    <li key={m.month}>
                      <TagPill
                        href={archiveHref(type, locale, { year: yearEntry.year, month: m.month })}
                        active={filter.month === m.month}
                        count={m.count}
                        size="sm"
                        prefetch={false}
                      >
                        {L.month(yearEntry.year, m.month)}
                      </TagPill>
                    </li>
                  ))}
                </ul>
              </nav>
            ) : null}
            {weeks.length ? (
              <nav aria-label={t('archive.filterWeek')}>
                <ul className={s.pills}>
                  {weeks.map((w) => (
                    <li key={w.start}>
                      <TagPill href={archiveHref(type, locale, { week: w.start })} active={filter.week === w.start} count={w.count} size="sm" prefetch={false}>
                        {t('archive.weekOf', { date: L.shortDay(w.start) })}
                      </TagPill>
                    </li>
                  ))}
                </ul>
              </nav>
            ) : null}
          </div>
        </div>
      </header>

      <div className={s.layout}>
        <div className={s.main}>
          {shown.length ? (
            <ol className={s.posts}>
              {shown.map((p) => (
                <li key={p.href} className={s.post}>
                  <time dateTime={p.date} className={s.date}>
                    {L.longDay(p.date)}
                  </time>
                  <Link href={p.href} prefetch={false} className={s.title}>
                    {p.title}
                  </Link>
                  {p.tags.length ? (
                    <ul className={s.tags} aria-label={t('blog.tags')}>
                      {p.tags.slice(0, 5).map((tag) => (
                        <li key={tag}>
                          <TagPill href={tagHref(tag)} size="sm" prefetch={false}>
                            {prettifyTag(tag)}
                          </TagPill>
                        </li>
                      ))}
                    </ul>
                  ) : null}
                </li>
              ))}
            </ol>
          ) : (
            <p>{t('archive.empty')}</p>
          )}
          <Pagination
            locale={locale}
            currentPage={page}
            totalPages={totalPages}
            firstHref={archiveHref(type, locale)}
            pageHref={`${archiveHref(type, locale)}/page`}
          />
        </div>
        <aside className={s.sidebar} aria-label={t('archive.sidebar')}>
          <div className={s.sidebarSticky}>
            <ArchiveSections type={type} locale={locale} posts={posts} active={filter} idBase={`tm-${type}-archive-page`} current="page" />
          </div>
        </aside>
      </div>
    </>
  );
}
