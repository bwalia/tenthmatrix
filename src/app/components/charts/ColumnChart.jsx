'use client';

import { useId, useState } from 'react';
import s from './Charts.module.scss';
import { DataTable, Legend, niceMax, fmt } from './parts';

const W = 720;
const PAD = { top: 12, right: 8, bottom: 30, left: 44 };

/**
 * Stacked column chart (one axis) with a hover/focus tooltip, a legend for two
 * or more series and a table view.
 *
 * props:
 *   data       [{ label, short?, values: { [seriesKey]: number } }]
 *   series     [{ key, label, slot }]   slot 1|2 picks the validated colour
 *   height     plot height in viewBox units (default 260)
 *   tickEvery  label every n-th column on the x axis (default 1)
 *   xLabel     optional axis title under the x axis
 *   title      accessible name for the figure
 *   column     table header for the category column
 *   tableLabel summary text for the table toggle
 *   totalLabel tooltip label for the stacked total
 *   locale     number formatting
 */
export default function ColumnChart({ data, series, height = 260, tickEvery = 1, xLabel, title, column, tableLabel, totalLabel = 'Total', locale = 'en' }) {
  const [active, setActive] = useState(null);
  const tipId = useId();
  const H = height + PAD.top + PAD.bottom + (xLabel ? 18 : 0);
  const plotW = W - PAD.left - PAD.right;
  const totals = data.map((d) => series.reduce((a, se) => a + (d.values[se.key] || 0), 0));
  const max = niceMax(Math.max(...totals));
  const ticks = [0, 0.25, 0.5, 0.75, 1].map((f) => Math.round(max * f));
  const step = plotW / data.length;
  const bw = Math.max(4, Math.min(36, step * 0.62));
  const y = (v) => PAD.top + height - (v / max) * height;
  const GAP = 2;

  const columnPath = (x, y0, y1, round) => {
    const h = y0 - y1;
    if (h <= 0) return '';
    const r = round ? Math.min(4, bw / 2, h) : 0;
    return `M${x},${y0} V${y1 + r} Q${x},${y1} ${x + r},${y1} H${x + bw - r} Q${x + bw},${y1} ${x + bw},${y1 + r} V${y0} Z`;
  };

  const a = active != null ? data[active] : null;

  return (
    <figure className={s.figure} aria-label={title}>
      {series.length > 1 && <Legend series={series} />}
      <div className={s.plot} onMouseLeave={() => setActive(null)}>
        <svg viewBox={`0 0 ${W} ${H}`} className={s.svg} role="img" aria-label={title}>
          {ticks.map((t) => (
            <g key={t}>
              <line x1={PAD.left} x2={W - PAD.right} y1={y(t)} y2={y(t)} className={t === 0 ? s.baseline : s.grid} />
              <text x={PAD.left - 8} y={y(t) + 4} textAnchor="end" className={s.tick}>
                {fmt(t, locale)}
              </text>
            </g>
          ))}
          {data.map((d, i) => {
            const x = PAD.left + i * step + (step - bw) / 2;
            let acc = 0;
            const visible = series.filter((se) => (d.values[se.key] || 0) > 0);
            return (
              <g key={d.label} className={active != null && active !== i ? s.dim : undefined}>
                {series.map((se) => {
                  const v = d.values[se.key] || 0;
                  if (!v) return null;
                  const isTop = visible[visible.length - 1] === se;
                  const y0 = y(acc) - (acc > 0 ? GAP : 0);
                  acc += v;
                  return <path key={se.key} d={columnPath(x, y0, y(acc), isTop)} className={s[`slot${se.slot}`]} />;
                })}
                {i % tickEvery === 0 && (
                  <text x={x + bw / 2} y={PAD.top + height + 18} textAnchor="middle" className={s.tick}>
                    {d.short ?? d.label}
                  </text>
                )}
                <rect
                  x={PAD.left + i * step}
                  y={PAD.top}
                  width={step}
                  height={height}
                  className={s.hit}
                  tabIndex={0}
                  role="button"
                  aria-label={`${d.label}: ${series.map((se) => `${se.label} ${fmt(d.values[se.key] || 0, locale)}`).join(', ')}`}
                  aria-describedby={active === i ? tipId : undefined}
                  onMouseEnter={() => setActive(i)}
                  onFocus={() => setActive(i)}
                  onBlur={() => setActive(null)}
                  onClick={() => setActive(i)}
                />
              </g>
            );
          })}
          {xLabel && (
            <text x={PAD.left + plotW / 2} y={H - 4} textAnchor="middle" className={s.axisTitle}>
              {xLabel}
            </text>
          )}
        </svg>
        {a && (
          <div
            id={tipId}
            role="status"
            className={s.tip}
            style={{
              left: `${((PAD.left + active * step + step / 2) / W) * 100}%`,
              transform: active > data.length / 2 ? 'translateX(calc(-100% - 12px))' : 'translateX(12px)',
            }}
          >
            <strong>{a.label}</strong>
            {series.map((se) => (
              <span key={se.key} className={s.tipRow}>
                <i className={`${s.swatch} ${s[`slot${se.slot}`]}`} aria-hidden="true" />
                {se.label}
                <b>{fmt(a.values[se.key] || 0, locale)}</b>
              </span>
            ))}
            {series.length > 1 && (
              <span className={s.tipTotal}>
                {totalLabel} <b>{fmt(totals[active], locale)}</b>
              </span>
            )}
          </div>
        )}
      </div>
      <DataTable data={data} series={series} column={column} label={tableLabel} locale={locale} />
    </figure>
  );
}
