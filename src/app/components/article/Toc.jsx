'use client';

import { useEffect, useState } from 'react';
import s from './Toc.module.scss';

/**
 * Table of contents ("On this page") with scroll-spy. headings: [{ id, text, level }] (h2/h3).
 * props: headings, label (nav aria-label and visible title),
 *        variant ('rail' | 'section' — a blog-sidebar section | 'inline' — collapsible, above the body)
 *
 * Links are plain #anchors (they work without JS). With JS, a click scrolls
 * smoothly unless the reader prefers reduced motion and updates the hash with
 * history.replaceState (no history entry per click).
 */
export default function Toc({ headings = [], label, variant = 'rail' }) {
  const [active, setActive] = useState(headings[0]?.id);

  useEffect(() => {
    if (!headings.length) return undefined;
    const els = headings.map((h) => document.getElementById(h.id)).filter(Boolean);
    if (!els.length) return undefined;
    const visible = new Map();
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) visible.set(e.target.id, e.isIntersecting);
        const firstVisible = els.find((el) => visible.get(el.id));
        if (firstVisible) {
          setActive(firstVisible.id);
          return;
        }
        // Between headings: the last one above the viewport top wins.
        const above = els.filter((el) => el.getBoundingClientRect().top < 120);
        if (above.length) setActive(above[above.length - 1].id);
      },
      { rootMargin: '-72px 0px -65% 0px', threshold: [0, 1] }
    );
    els.forEach((el) => io.observe(el));
    return () => io.disconnect();
  }, [headings]);

  if (headings.length < 2) return null;

  const onClick = (e, id) => {
    const el = document.getElementById(id);
    if (!el || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
    e.preventDefault();
    const reduce = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    el.scrollIntoView({ behavior: reduce ? 'auto' : 'smooth', block: 'start' });
    window.history.replaceState(window.history.state, '', `#${encodeURIComponent(id)}`);
    setActive(id);
    // Move focus for keyboard/screen-reader users without a second jump.
    if (!el.hasAttribute('tabindex')) el.setAttribute('tabindex', '-1');
    el.focus({ preventScroll: true });
  };

  const list = (
    <ol className={s.list}>
      {headings.map((h) => (
        <li key={h.id} className={h.level === 3 ? s.sub : undefined}>
          <a href={`#${h.id}`} className={s.link} aria-current={active === h.id ? 'true' : undefined} onClick={(e) => onClick(e, h.id)}>
            {h.text}
          </a>
        </li>
      ))}
    </ol>
  );

  if (variant === 'inline') {
    return (
      <details className={`tm-toc ${s.inline}`}>
        <summary className={s.summary}>{label}</summary>
        <nav aria-label={label}>{list}</nav>
      </details>
    );
  }
  return (
    <nav className={`tm-toc ${variant === 'section' ? s.section : s.rail}`} aria-label={label}>
      <p className={s.title}>{label}</p>
      {list}
    </nav>
  );
}
