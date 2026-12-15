import s from './BlogSidebar.module.scss';

/** Count pill: the number is visual; screen readers hear "(N posts)". */
export default function Count({ value, label }) {
  return (
    <>
      <span className={s.count} aria-hidden="true">
        {value}
      </span>
      <span className="tm-visually-hidden"> ({label})</span>
    </>
  );
}
