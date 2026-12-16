'use client';

import { useEffect, useRef, useState } from 'react';
import { useTranslations } from 'next-intl';
import { CheckCircle2, AlertCircle, Send } from 'lucide-react';
import { leadsEndpoint } from '@/utils/opsapiEnv.mjs';
import { chatNotes } from '@/app/components/chat/chatStore';
import s from './ContactForm.module.scss';

/* Where enquiries go: the OpsAPI public CRM lead-capture endpoint,
   POST {base}/api/v2/public/leads/tenthmatrix.

   {base} is resolved per environment at runtime from the host the page is
   served on (int/test/acc/www.tenthmatrix.com → int-/test-/acc-/api.tenthmatrix.com).
   It cannot come from a runtime env var: one image is shared by every
   environment and Next inlines NEXT_PUBLIC_* at build time. See
   src/utils/opsapiEnv.mjs and `npm run verify:opsapi`. */

const EMPTY = { name: '', email: '', phone: '', company: '', bestTime: '', projectType: '', systems: '', checker: '', comments: '', website: '' };
const PHONE_ALLOWED = /^[0-9+()\-.\s]*$/;
const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/;

/* crm_leads stores first/last separately (first_name NOT NULL): split on the
   first space and keep the rest. */
const splitName = (fullName) => {
  const parts = fullName.trim().split(/\s+/);
  return { first_name: parts[0] || '', last_name: parts.length > 1 ? parts.slice(1).join(' ') : undefined };
};

/**
 * Lead form. Optional `projectTypes` (string[]) adds a project-type select;
 * the choice is prefixed to `comments` so the OpsAPI lead schema is unchanged.
 * `projectTypeLabel` / `messageLabel` / `messageHint` override the default copy.
 * `initialMessage` pre-fills the message (e.g. the AI agent journey's blueprint)
 * and follows it while the visitor hasn't typed in the field.
 * `variant="call"` is the short Book a call form: name, company, email, the job
 * that slows you down and the best time to talk (no phone or project type).
 * Company and time are folded into `comments`, so the lead schema is unchanged.
 * `variant="task"` is the homepage "Send us the task" form: name, email, the
 * task, the systems it touches and who checks the result (the three things the
 * homepage asks for). Systems and checker are folded into `comments` the same way.
 */
export default function ContactForm({
  apiUrl,
  source = 'tenthmatrix_contact_form',
  projectTypes,
  projectTypeLabel,
  messageLabel,
  messageHint,
  initialMessage,
  variant = 'default',
}) {
  const isCall = variant === 'call';
  const isTask = variant === 'task';
  const t = useTranslations('form');
  const [form, setForm] = useState(EMPTY);
  const [errors, setErrors] = useState({});
  const [status, setStatus] = useState('idle'); // idle | sending | done | error

  // Arriving from the chat's "Send an enquiry" (?from=chat): start the message
  // with what the visitor already told the assistant. Read after mount, so the
  // statically exported page needs no search params at build time.
  useEffect(() => {
    if (new URLSearchParams(window.location.search).get('from') !== 'chat') return;
    const notes = chatNotes();
    // sessionStorage only exists after hydration; setting it in the first render would mismatch.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    if (notes) setForm((f) => (f.comments ? f : { ...f, comments: notes }));
  }, []);

  const lastInitial = useRef('');
  useEffect(() => {
    if (!initialMessage) return;
    setForm((f) => (f.comments && f.comments !== lastInitial.current ? f : { ...f, comments: initialMessage }));
    lastInitial.current = initialMessage;
  }, [initialMessage]);

  const set = (name) => (e) => setForm((f) => ({ ...f, [name]: e.target.value }));

  const composeComments = () => {
    const body = form.comments.trim();
    if (isCall) {
      const head = [
        '[Book a call]',
        form.company.trim() && `Company: ${form.company.trim()}`,
        form.bestTime.trim() && `Best time to talk: ${form.bestTime.trim()}`,
      ].filter(Boolean);
      return `${head.join('\n')}\n\n${body}`;
    }
    if (isTask) {
      const head = [
        '[Send us the task]',
        form.systems.trim() && `Systems it touches: ${form.systems.trim()}`,
        form.checker.trim() && `Who checks the result: ${form.checker.trim()}`,
      ].filter(Boolean);
      return `${head.join('\n')}\n\n${body}`;
    }
    return form.projectType ? `[${form.projectType}]\n${body}` : body;
  };

  const validate = () => {
    const e = {};
    if (!form.name.trim()) e.name = t('nameRequired');
    if (!form.email.trim()) e.email = t('emailRequired');
    else if (!EMAIL_RE.test(form.email.trim())) e.email = t('emailInvalid');
    const digits = form.phone.replace(/\D/g, '').length;
    if (form.phone && (!PHONE_ALLOWED.test(form.phone) || digits < 7 || digits > 15)) e.phone = t('phoneInvalid');
    if (!form.comments.trim()) e.comments = isTask ? t('taskRequired') : t('messageRequired');
    setErrors(e);
    return Object.keys(e).length === 0;
  };

  const submit = async (e) => {
    e.preventDefault();
    if (status === 'sending' || !validate()) return;
    if (form.website) {
      setStatus('done'); // honeypot filled: pretend success, send nothing
      return;
    }
    setStatus('sending');
    try {
      const res = await fetch(leadsEndpoint({ override: apiUrl }), {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          ...splitName(form.name),
          email: form.email.trim(),
          phone: form.phone.trim() || undefined,
          comments: composeComments(),
          source,
          channel: 'web',
          landing_page_url: window.location.href,
          referrer_url: document.referrer || undefined,
        }),
      });
      /* 201 captured, 200 duplicate within 5 minutes (still success), or
         4xx/5xx { success:false, error }. Proxies can answer HTML — parse defensively. */
      const data = await res.json().catch(() => null);
      if (!res.ok || !data?.success) throw new Error(data?.error || `HTTP ${res.status}`);
      setForm(EMPTY);
      setStatus('done');
    } catch (err) {
      console.error('Lead submission failed:', err);
      setStatus('error');
    }
  };

  const field = (name, label, props = {}) => (
    <div className={`${s.field} ${props.wide ? s.wide : ''}`}>
      <label className="tm-label" htmlFor={`tm-${name}`}>
        {label}
        {props.optional ? <span className={s.optional}> {t('optional')}</span> : null}
      </label>
      {props.multiline ? (
        <textarea
          id={`tm-${name}`}
          className="tm-input"
          name={name}
          rows={props.rows || 6}
          value={form[name]}
          onChange={set(name)}
          aria-invalid={!!errors[name]}
          aria-describedby={errors[name] ? `tm-${name}-err` : props.hint ? `tm-${name}-hint` : undefined}
          aria-required={!props.optional}
        />
      ) : (
        <input
          id={`tm-${name}`}
          className="tm-input"
          name={name}
          type={props.type || 'text'}
          autoComplete={props.autoComplete}
          value={form[name]}
          onChange={set(name)}
          aria-invalid={!!errors[name]}
          aria-describedby={errors[name] ? `tm-${name}-err` : undefined}
          aria-required={!props.optional}
        />
      )}
      {props.hint && !errors[name] ? (
        <p id={`tm-${name}-hint`} className={s.hint}>
          {props.hint}
        </p>
      ) : null}
      {errors[name] ? (
        <p id={`tm-${name}-err`} className={s.error}>
          <AlertCircle aria-hidden="true" size={14} />
          {errors[name]}
        </p>
      ) : null}
    </div>
  );

  return (
    <form className={`tm-form tm-contact-form ${s.form}`} onSubmit={submit} noValidate>
      {field('name', t('name'), { autoComplete: 'name' })}
      {isCall ? field('company', t('company'), { autoComplete: 'organization', optional: true }) : null}
      {field('email', t('email'), { type: 'email', autoComplete: 'email', wide: isCall })}
      {isCall || isTask ? null : field('phone', t('phone'), { type: 'tel', autoComplete: 'tel', optional: true, wide: true })}
      {!isCall && projectTypes?.length ? (
        <div className={`${s.field} ${s.wide}`}>
          <label className="tm-label" htmlFor="tm-projectType">
            {projectTypeLabel || t('projectType')}
            <span className={s.optional}> {t('optional')}</span>
          </label>
          <select id="tm-projectType" className="tm-input" name="projectType" value={form.projectType} onChange={set('projectType')}>
            <option value="">{t('projectTypeAny')}</option>
            {projectTypes.map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </select>
        </div>
      ) : null}
      {isTask
        ? field('comments', t('taskLabel'), { multiline: true, rows: 4, wide: true, hint: t('taskHint') })
        : field('comments', messageLabel || t('message'), { multiline: true, wide: true, hint: messageHint || t('messageHint') })}
      {isTask ? field('systems', t('systemsLabel'), { optional: true, hint: t('systemsHint') }) : null}
      {isTask ? field('checker', t('checkerLabel'), { optional: true, hint: t('checkerHint') }) : null}
      {isCall ? field('bestTime', t('bestTime'), { optional: true, wide: true, hint: t('bestTimeHint') }) : null}
      <div className="tm-visually-hidden" aria-hidden="true">
        <label htmlFor="tm-website">Website</label>
        <input id="tm-website" name="website" tabIndex={-1} autoComplete="off" value={form.website} onChange={set('website')} />
      </div>
      <div className={s.foot}>
        <button type="submit" className={s.submit} disabled={status === 'sending'}>
          <Send aria-hidden="true" size={18} strokeWidth={1.75} />
          {status === 'sending' ? t('sending') : isCall ? t('submitCall') : isTask ? t('submitTask') : t('submit')}
        </button>
        {isCall || isTask ? <p className={s.reply}>{t('replyTime')}</p> : null}
        <p className={s.privacy}>{t('privacy')}</p>
      </div>
      <div role="status" aria-live="polite" className={s.statusWrap}>
        {status === 'done' ? (
          <p className={s.success}>
            <CheckCircle2 aria-hidden="true" size={18} />
            {t('submitSuccess')}
          </p>
        ) : status === 'error' ? (
          <p className={s.failure}>
            <AlertCircle aria-hidden="true" size={18} />
            {t('submitError')}
          </p>
        ) : null}
      </div>
    </form>
  );
}
