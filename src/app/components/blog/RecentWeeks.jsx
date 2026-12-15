import Link from 'next/link';
import Count from './Count';
import s from './BlogSidebar.module.scss';

/** Last few Monday-start weeks with posts, each linking to its week archive. props: idBase, title, weeks */
export default function RecentWeeks({ idBase, title, weeks = [], current = 'true' }) {
  if (!weeks.length) return null;
  return (
    <nav className={s.section} aria-labelledby={`${idBase}-weeks`}>
      <h2 id={`${idBase}-weeks`} className={s.heading}>
        {title}
      </h2>
      <ul className={s.list}>
        {weeks.map((w) => (
          <li key={w.start} className={s.row}>
            <Link href={w.href} prefetch={false} className={s.periodLink} aria-current={w.active ? current : undefined}>
              {w.label}
            </Link>
            <Count value={w.count} label={w.countLabel} />
          </li>
        ))}
      </ul>
    </nav>
  );
}
