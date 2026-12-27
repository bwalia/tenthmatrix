import test from 'node:test';
import assert from 'node:assert/strict';
import {
  toDay,
  weekStart,
  isWeekStart,
  buildArchiveTree,
  recentWeeks,
  filterPosts,
  archivePeriods,
  archivePageCount,
  relatedPosts,
  relatedPages,
  tagSlug,
} from '../src/lib/archive.mjs';

const post = (key, date, tags = [], title = key) => ({ key, href: `/en/x/${key}`, date, tags, title, keywords: [] });

test('toDay: normalises ISO, YYYY-MM-DD, unix seconds and junk (UTC)', () => {
  assert.equal(toDay('2026-12-14'), '2026-12-14');
  assert.equal(toDay('2026-12-14T23:30:00Z'), '2026-12-14');
  assert.equal(toDay('2026-11-20 10:00:00'), '2026-11-20');
  assert.equal(toDay(1795168800), '2026-11-20');
  assert.equal(toDay('1795168800'), '2026-11-20');
  assert.equal(toDay(''), null);
  assert.equal(toDay('not a date'), null);
});

test('weekStart: weeks start on Monday', () => {
  assert.equal(weekStart('2026-12-14'), '2026-12-14'); // Monday
  assert.equal(weekStart('2026-12-20'), '2026-12-14'); // Sunday
  assert.equal(weekStart('2026-12-15'), '2026-12-14');
  assert.equal(weekStart('2027-01-01'), '2026-12-28'); // crosses a year
  assert.ok(isWeekStart('2026-12-14'));
  assert.ok(!isWeekStart('2026-12-15'));
  assert.ok(!isWeekStart('2026-12-1'));
});

const posts = [
  post('a', '2026-12-15', ['ai-agents', 'claude']),
  post('b', '2026-12-14', ['ai-agents']),
  post('c', '2026-12-02', ['devops']),
  post('d', '2026-11-20', ['claude']),
  post('e', '2025-05-01', ['rust']),
  post('f', null, ['rust']), // undated: never counted
];

test('buildArchiveTree: this week/month, years and months desc with counts', () => {
  const tree = buildArchiveTree(posts, { now: new Date('2026-12-16T12:00:00Z') });
  assert.deepEqual(tree.thisWeek, { start: '2026-12-14', count: 2 });
  assert.deepEqual(tree.thisMonth, { year: '2026', month: '12', count: 3 });
  assert.deepEqual(tree.years, [
    { year: '2026', count: 4, months: [{ month: '12', count: 3 }, { month: '11', count: 1 }] },
    { year: '2025', count: 1, months: [{ month: '05', count: 1 }] },
  ]);
});

test('recentWeeks: last n weeks that have posts', () => {
  assert.deepEqual(recentWeeks(posts, 2), [
    { start: '2026-12-14', count: 2 },
    { start: '2026-11-30', count: 1 },
  ]);
  assert.equal(recentWeeks(posts, 10).length, 4);
});

test('filterPosts + archivePeriods agree with the tree', () => {
  assert.deepEqual(filterPosts(posts, { year: '2026', month: '12' }).map((p) => p.key), ['a', 'b', 'c']);
  assert.deepEqual(filterPosts(posts, { year: '2025' }).map((p) => p.key), ['e']);
  assert.deepEqual(filterPosts(posts, { week: '2026-12-14' }).map((p) => p.key), ['a', 'b']);
  assert.equal(filterPosts(posts).length, 5);
  const periods = archivePeriods(posts);
  assert.deepEqual(periods.years, ['2026', '2025']);
  assert.equal(periods.months.length, 3);
  assert.deepEqual(periods.weeks.sort(), ['2025-04-28', '2026-11-16', '2026-11-30', '2026-12-14']);
  assert.equal(archivePageCount(0), 1);
  assert.equal(archivePageCount(41, 20), 3);
});

test('relatedPosts: scores shared tags ×3 and title tokens ×1, drops zero, excludes current', () => {
  const current = post('a', '2026-12-15', ['ai-agents', 'claude'], 'Claude Code agents in production');
  const pool = [
    current,
    post('b', '2026-12-14', ['ai-agents'], 'Something else'), // 3
    post('d', '2026-11-20', ['claude', 'ai-agents'], 'Unrelated title'), // 6
    post('g', '2026-10-01', [], 'Running agents in production'), // 2 (agents, production)
    post('e', '2025-05-01', ['rust'], 'Rust tips'), // 0 → dropped
  ];
  assert.deepEqual(relatedPosts(current, pool, 5).map((p) => p.key), ['d', 'b', 'g']);
  assert.deepEqual(relatedPosts(current, pool, 1).map((p) => p.key), ['d']);
  assert.deepEqual(relatedPosts(post('z', null, [], 'Zebra'), pool), []);
});

test('relatedPages: keyword must match a tag or a whole title phrase', () => {
  const pages = [
    { href: '/en/proxy10x', keywords: ['proxy10x'] },
    { href: '/en/ai-agents', keywords: ['ai-agents'] },
    { href: '/en/opsapi', keywords: ['opsapi'] },
  ];
  const p = { href: '/en/x/y', title: 'Routing AI agents through Proxy10x', tags: ['devops'] };
  assert.deepEqual(relatedPages(p, pages, 3).map((x) => x.href), ['/en/proxy10x', '/en/ai-agents']);
  assert.deepEqual(relatedPages({ title: 'Opsapimatic', tags: [] }, pages), []);
  assert.equal(tagSlug('AI Agents'), 'ai-agents');
});

test('TOC: headings get slug ids, duplicates get -2/-3, existing ids are kept and reserved', async () => {
  const { prepareArticleHtml, prepareHeadingBlocks } = await import('../src/lib/articleHtml.js');
  const { html, headings } = prepareArticleHtml(
    '<h1>Intro</h1><h2>Set up</h2><p>x</p><h3>Set up</h3><h2>Set &amp; go</h2><h2>Set up</h2><h2 id="set-up-3">Kept</h2><h2></h2>'
  );
  assert.deepEqual(
    headings.map((h) => [h.id, h.level]),
    [
      ['intro', 2],
      ['set-up', 2],
      ['set-up-2', 3],
      ['set-go', 2],
      ['set-up-4', 2],
      ['set-up-3', 2],
    ]
  );
  assert.ok(!/<h1/.test(html), 'content h1 is demoted to h2');
  assert.match(html, /<h3 id="set-up-2">Set up<\/h3>/);
  assert.match(html, /<h2 id="set-up-3">Kept<\/h2>/);

  const { blocks, headings: blockHeadings } = prepareHeadingBlocks([
    { type: 'h2', text: 'Why it matters' },
    { type: 'p', text: 'x' },
    { type: 'h3', text: 'Why it matters' },
    { type: 'h2', id: 'why-it-matters-2', text: 'Already set' },
  ]);
  assert.deepEqual(blockHeadings.map((h) => h.id), ['why-it-matters', 'why-it-matters-3', 'why-it-matters-2']);
  assert.equal(blocks[0].id, 'why-it-matters');
  assert.equal(blocks[1].id, undefined);
});
