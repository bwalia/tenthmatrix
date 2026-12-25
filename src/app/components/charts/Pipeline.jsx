import { ClipboardList, Bot, ShieldCheck, Workflow, UserCheck, GitBranch, RotateCcw, Check } from 'lucide-react';
import s from './Pipeline.module.scss';

const ICONS = [ClipboardList, Bot, ShieldCheck, Workflow, UserCheck, GitBranch];

/**
 * Delivery pipeline: six gated steps in order, the fix loop back to the
 * coding agents, and the Ring Promoter rings with a QA gate before each.
 * Plain HTML (an ordered list) so it reflows on small screens and reads in
 * order with a screen reader.
 *
 * props: steps [{ title, who, text }], loop, rings [names], ringsLabel, gateLabel
 */
export default function Pipeline({ steps, loop, rings, ringsLabel, gateLabel }) {
  return (
    <div className={s.wrap}>
      <ol className={s.steps}>
        {steps.map((st, i) => {
          const Icon = ICONS[i] || Check;
          return (
            <li key={st.title} className={`${s.step} ${i === 1 ? s.agents : ''} ${i === 2 ? s.qa : ''}`}>
              <span className={s.num}>{String(i + 1).padStart(2, '0')}</span>
              <Icon size={22} aria-hidden="true" className={s.icon} />
              <strong className={s.title}>{st.title}</strong>
              <span className={s.who}>{st.who}</span>
              <span className={s.text}>{st.text}</span>
              {i === 1 && (
                <span className={s.parallel} aria-hidden="true">
                  <i />
                  <i />
                  <i />
                </span>
              )}
            </li>
          );
        })}
      </ol>
      <p className={s.loop}>
        <RotateCcw size={18} aria-hidden="true" />
        {loop}
      </p>
      <div className={s.rings} aria-label={ringsLabel}>
        <span className={s.ringsLabel}>{ringsLabel}</span>
        <ol className={s.ringList}>
          {rings.map((r) => (
            <li key={r} className={s.ring}>
              <span className={s.gate}>
                <Check size={14} aria-hidden="true" />
                {gateLabel}
              </span>
              <span className={`${s.ringName} ${r === 'prod' ? s.prod : ''}`}>{r}</span>
            </li>
          ))}
        </ol>
      </div>
    </div>
  );
}
