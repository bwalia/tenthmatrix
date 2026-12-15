import Link from 'next/link';
import s from './BlogSidebar.module.scss';

/** Related posts (scored, never padded) + matching internal pages. Hidden when empty. props: idBase, title, posts, pages */
export default function RelatedLinks({ idBase, title, posts = [], pages = [] }) {
  if (!posts.length && !pages.length) return null;
  return (
    <nav className={s.section} aria-labelledby={`${idBase}-related`}>
      <h2 id={`${idBase}-related`} className={s.heading}>
        {title}
      </h2>
      <ul className={`${s.list} ${s.related}`}>
        {posts.map((p) => (
          <li key={p.href}>
            <Link href={p.href} prefetch={false} className={s.relatedLink}>
              {p.title}
            </Link>
          </li>
        ))}
        {pages.map((p) => (
          <li key={p.href}>
            <Link href={p.href} prefetch={false} className={`${s.relatedLink} ${s.sitePage}`}>
              {p.title}
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}
