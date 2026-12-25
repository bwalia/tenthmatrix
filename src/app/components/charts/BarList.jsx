import s from './Charts.module.scss';
import { DataTable, fmt } from './parts';

/**
 * Horizontal bars for a few named categories, one series, every bar directly
 * labelled with its value and share (so no tooltip is needed), plus a table.
 *
 * props: data [{ label, value, tone? }]  tone 'muted' greys a bar out
 *        seriesLabel, column, tableLabel, title, locale
 */
export default function BarList({ data, seriesLabel, column, tableLabel, title, locale = 'en' }) {
  const max = Math.max(...data.map((d) => d.value));
  const total = data.reduce((a, d) => a + d.value, 0);
  const pct = (v) => new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 0 }).format(v / total);
  return (
    <figure className={s.figure} aria-label={title}>
      <ul className={s.bars}>
        {data.map((d) => (
          <li key={d.label} className={s.barRow}>
            <span className={s.barLabel}>{d.label}</span>
            <span className={s.barTrack}>
              <span
                className={`${s.bar} ${d.tone === 'muted' ? s.slotMuted : d.tone === 'alt' ? s.slot2 : s.slot1}`}
                style={{ width: `${Math.max(1, (d.value / max) * 100)}%` }}
              />
            </span>
            <span className={s.barValue}>
              <b>{fmt(d.value, locale)}</b> {pct(d.value)}
            </span>
          </li>
        ))}
      </ul>
      <DataTable
        data={data.map((d) => ({ label: d.label, values: { v: d.value } }))}
        series={[{ key: 'v', label: seriesLabel }]}
        column={column}
        label={tableLabel}
        locale={locale}
      />
    </figure>
  );
}
