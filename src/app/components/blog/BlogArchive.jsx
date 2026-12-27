'use client';

import { useState } from 'react';
import Link from 'next/link';
import { ChevronDown } from 'lucide-react';
import Count from './Count';
import s from './BlogSidebar.module.scss';

function PeriodLink({ href, active, current, children }) {
  if (!href) return <span className={s.periodText}>{children}</span>;
  return (
    <Link href={href} prefetch={false} className={s.periodLink} aria-current={active ? current : undefined}>
      {children}
    </Link>
  );
}

/**
 * Blog archive: This week / This month, then years (links) with a chevron
 * toggle that reveals the year's months (links). Everything is rendered on
 * the server (crawlable links); this component only owns the open/closed state.
 *
 * props: idBase, title, view (from archiveView + labels), labels { thisWeek, thisMonth },
 *        current — aria-current value for the highlighted period ('page' on archive pages)
 */
export default function BlogArchive({ idBase, title, view, labels, current = 'true' }) {
  const [open, setOpen] = useState(() => new Set(view.years.filter((y) => y.open).map((y) => y.year)));
  const toggle = (year) =>
    setOpen((prev) => {
      const next = new Set(prev);
      if (next.has(year)) next.delete(year);
      else next.add(year);
      return next;
    });

  return (
    <nav className={s.section} aria-labelledby={`${idBase}-title`}>
      <h2 id={`${idBase}-title`} className={s.heading}>
        {title}
      </h2>
      <ul className={s.list}>
        {[
          ['week', labels.thisWeek, view.thisWeek],
          ['month', labels.thisMonth, view.thisMonth],
        ].map(([key, label, p]) => (
          <li key={key} className={s.row}>
            <PeriodLink href={p.href} active={p.active} current={current}>
              <span className={s.periodKicker}>{label}</span>
              <span>{p.label}</span>
            </PeriodLink>
            <Count value={p.count} label={p.countLabel} />
          </li>
        ))}
      </ul>
      {view.years.length ? (
        <ul className={`${s.list} ${s.years}`}>
          {view.years.map((y) => {
            const isOpen = open.has(y.year);
            const panel = `${idBase}-y${y.year}`;
            return (
              <li key={y.year}>
                <div className={s.row}>
                  <PeriodLink href={y.href} active={y.active} current={current}>
                    {y.year}
                  </PeriodLink>
                  <Count value={y.count} label={y.countLabel} />
                  <button
                    type="button"
                    className={s.toggle}
                    aria-expanded={isOpen}
                    aria-controls={panel}
                    aria-label={y.toggleLabel}
                    onClick={() => toggle(y.year)}
                  >
                    <ChevronDown aria-hidden="true" size={16} strokeWidth={2} />
                  </button>
                </div>
                <ul id={panel} className={`${s.list} ${s.months}`} hidden={!isOpen}>
                  {y.months.map((m) => (
                    <li key={m.key} className={s.row}>
                      <PeriodLink href={m.href} active={m.active} current={current}>
                        {m.label}
                      </PeriodLink>
                      <Count value={m.count} label={m.countLabel} />
                    </li>
                  ))}
                </ul>
              </li>
            );
          })}
        </ul>
      ) : null}
    </nav>
  );
}
