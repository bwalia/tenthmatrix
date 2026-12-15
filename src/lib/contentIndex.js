/**
 * Content types that get the blog sidebar + archive (blog posts, technical
 * notes, insights), and one cached loader per type that turns its data layer
 * into the normalised post list src/lib/archive.mjs works on:
 *   { key, title, href, date: 'YYYY-MM-DD', tags: ['tag-slug'], keywords: ['…'] }
 *
 * The loaders reuse the listing pages' sources (blog: committed pages/*.json +
 * the tagged CMS overlay; notes: articles.json per locale; insights: the
 * insight JSON per locale), wrapped in React cache() so a detail page and its
 * sidebar read the index once per request/build.
 */
import { cache } from 'react';
import { getAllPostSummaries } from '@/lib/cms';
import { localizeBlogMetaList } from '@/utils/loadBlog';
import { loadArticles } from '@/utils/articlesLocale';
import { listInsights } from '@/utils/loadInsight';
import { articleDate } from '@/lib/contentView';
import { isSample } from '@/utils/text';
import { toDay, tagSlug } from '@/lib/archive.mjs';

const tagNames = (tags) =>
  (Array.isArray(tags) ? tags : [])
    .map((t) => (typeof t === 'string' ? t : t?.slug || t?.name))
    .map(tagSlug)
    .filter(Boolean);

const splitKeywords = (v) =>
  (Array.isArray(v) ? v : String(v || '').split(','))
    .map((x) => String(x).trim())
    .filter(Boolean);

/**
 * type → { base (path under /{locale}), i18n keys, loader }.
 * `archiveKey` is the messages namespace under `archive.types`.
 */
export const CONTENT_TYPES = {
  blog: { id: 'blog', base: '/docs/blogs', listKey: 'blog.title' },
  notes: { id: 'notes', base: '/technical-notes', listKey: 'articlesPage.title' },
  insights: { id: 'insights', base: '/insights', listKey: 'nav.items.insights.label' },
};

const loadBlogPosts = cache(async (locale) => {
  const raw = (await getAllPostSummaries()).filter((b) => b?.slug && !isSample(b.slug));
  return localizeBlogMetaList(raw, locale).map((b) => ({
    key: b.slug,
    title: b.title,
    href: `/${locale}/docs/blogs/${b.slug}`,
    date: toDay(b.published_date || b.created_at),
    tags: tagNames(b.tags),
    keywords: [],
  }));
});

const loadNotePosts = cache(async (locale) => {
  const articles = await loadArticles(locale);
  return (articles?.data?.content || [])
    .filter((a) => a?.code && !isSample(a.code))
    .map((a) => ({
      key: a.code,
      title: a.title,
      href: `/${locale}/technical-notes/${a.code}`,
      date: toDay(articleDate(a)),
      tags: tagNames((a.cats || []).map((c) => c?.cat_name)),
      keywords: splitKeywords(a.meta_keywords),
    }));
});

const loadInsightPosts = cache(async (locale) => {
  const items = await listInsights(locale);
  return items
    .filter((i) => i?.slug && !isSample(i.slug))
    .map((i) => ({
      key: i.slug,
      title: i.title,
      href: `/${locale}/insights/${i.slug}`,
      date: toDay(i.published_iso),
      tags: tagNames(i.tags),
      keywords: splitKeywords(i.meta?.keywords),
    }));
});

const LOADERS = { blog: loadBlogPosts, notes: loadNotePosts, insights: loadInsightPosts };

/** Normalised post list for a content type in a locale. */
export async function loadTypePosts(type, locale) {
  const load = LOADERS[type];
  return load ? load(locale) : [];
}

/** Absolute (locale-prefixed) archive URLs for a type. */
export function archiveHref(type, locale, { year, month, week, page } = {}) {
  const root = `/${locale}${CONTENT_TYPES[type].base}/archive`;
  if (week) return `${root}/week/${week}`;
  if (year && month) return `${root}/${year}/${String(month).padStart(2, '0')}`;
  if (year) return `${root}/${year}`;
  if (page && Number(page) > 1) return `${root}/page/${page}`;
  return root;
}
