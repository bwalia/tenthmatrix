/**
 * Internal site pages the sidebar's "Related links" may add after related
 * posts — configuration, not content. A page is offered only when one of its
 * keywords is a tag/keyword of the current post or a whole phrase in its
 * title (see relatedPages() in src/lib/archive.mjs). The visible label is the
 * page's own localised title (data file meta.title, before the " | " suffix).
 */
import { loadLocaleData } from '@/utils/loadLocaleData';
import { relatedPages } from '@/lib/archive.mjs';

export const RELATED_PAGE_MAP = [
  { href: '/proxy10x', file: 'proxy10x.json', keywords: ['proxy10x', 'wslproxy', 'wsl-proxy', 'api-gateway', 'waf'] },
  { href: '/wsl-vault', file: 'wsl-vault.json', keywords: ['vault10x', 'wslvault', 'wsl-vault', 'secrets-management'] },
  { href: '/opsapi', file: 'opsapi.json', keywords: ['opsapi'] },
  { href: '/daybook', file: 'daybook.json', keywords: ['daybook', 'self-assessment', 'hmrc', 'tax-return'] },
  { href: '/sysops247', file: 'sysops247.json', keywords: ['sysops247', 'sysops-24-7', 'uptime-monitoring'] },
  { href: '/jobshout', file: 'jobshout.json', keywords: ['jobshout'] },
  { href: '/ring-promoter', file: 'ring-promoter.json', keywords: ['ring-promoter'] },
  { href: '/fixloop', file: 'fixloop.json', keywords: ['fixloop'] },
  { href: '/claude-agents', file: 'claude-agents.json', keywords: ['claude-code', 'claude-agents', 'anthropic'] },
  { href: '/openai-agents', file: 'openai-agents.json', keywords: ['openai-agents', 'openai'] },
  { href: '/grok-bot', file: 'grok-bot.json', keywords: ['grok'] },
  { href: '/ai-agents', file: 'ai-agents.json', keywords: ['ai-agents', 'agentic-ai'] },
];

const titleOf = (data) => {
  const raw = data?.meta?.title || data?.hero?.title || data?.title || '';
  return String(raw).split(' | ')[0].trim();
};

/** [{ href, title }] internal pages relevant to `post` (locale-prefixed), up to n. */
export async function relatedSitePages(post, locale, n = 2) {
  const hits = relatedPages(post, RELATED_PAGE_MAP.map((p) => ({ ...p, href: `/${locale}${p.href}` })), n);
  const out = [];
  for (const hit of hits) {
    try {
      const title = titleOf(await loadLocaleData(hit.file, locale));
      if (title) out.push({ href: hit.href, title });
    } catch {
      /* page data missing: skip it */
    }
  }
  return out;
}
