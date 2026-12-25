import s from './Charts.module.scss';

/** Round a maximum up to a tidy axis top (1, 2, 2.5 or 5 × 10^n), in four ticks. */
export function niceMax(v) {
  if (!v || v <= 0) return 1;
  const raw = v / 4;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((m) => m >= raw);
  return step * 4;
}

export const fmt = (n, locale = 'en') => new Intl.NumberFormat(locale).format(n);

/** Legend: a swatch and the series name in text ink (identity never by colour alone). */
export function Legend({ series }) {
  return (
    <ul className={s.legend}>
      {series.map((se) => (
        <li key={se.key}>
          <i className={`${s.swatch} ${s[`slot${se.slot}`]}`} aria-hidden="true" />
          {se.label}
        </li>
      ))}
    </ul>
  );
}

/** The table view every chart carries, collapsed under a disclosure. */
export function DataTable({ data, series, column, label, locale }) {
  return (
    <details className={s.table}>
      <summary>{label}</summary>
      <div className={s.tableScroll}>
        <table>
          <thead>
            <tr>
              <th scope="col">{column}</th>
              {series.map((se) => (
                <th scope="col" key={se.key}>
                  {se.label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {data.map((d) => (
              <tr key={d.label}>
                <th scope="row">{d.label}</th>
                {series.map((se) => (
                  <td key={se.key}>{fmt(d.values[se.key] || 0, locale)}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  );
}
