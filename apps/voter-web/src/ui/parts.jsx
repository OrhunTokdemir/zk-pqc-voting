// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useEffect, useId, useRef, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { useErrorText } from './i18n.jsx';

/** A screen: its heading gets the focus, so that a screen reader announces the change. */
export function Screen({ title, back, onBack, children }) {
  const heading = useRef(null);
  useEffect(() => {
    // A field with autoFocus keeps it.
    if (!document.activeElement?.closest('main')) heading.current?.focus();
  }, []);
  return (
    <main>
      {onBack && (
        <button type="button" className="link" onClick={onBack}>
          ← {back}
        </button>
      )}
      <h1 ref={heading} tabIndex={-1}>
        {title}
      </h1>
      {children}
    </main>
  );
}

export function Notice({ kind = 'info', title, children }) {
  return (
    <div className={`notice ${kind}`} role={kind === 'danger' ? 'alert' : undefined}>
      {title && <strong>{title}</strong>}
      <div>{children}</div>
    </div>
  );
}

/** An error as a sentence. `detail` is what a service said about it, word for word. */
export function ErrorNotice({ code, detail }) {
  const text = useErrorText();
  return code ? (
    <Notice kind="danger">
      {text(code)}
      {detail && <small className="detail">{detail}</small>}
    </Notice>
  ) : null;
}

/** The current time in Unix seconds, read again every `every` seconds: screens change with the schedule. */
export function useNow(every = 5) {
  const read = () => Math.floor(Date.now() / 1000);
  const [now, setNow] = useState(read);
  useEffect(() => {
    const timer = setInterval(() => setNow(read()), every * 1000);
    return () => clearInterval(timer);
  }, [every]);
  return now;
}

export function Field({ label, hint, ...input }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <input id={id} aria-describedby={hint ? `${id}-hint` : undefined} {...input} />
      {hint && <small id={`${id}-hint`}>{hint}</small>}
    </div>
  );
}

/**
 * A form around one operation: one run at a time, its error above the button. `onSubmit` gets the typed
 * values by field name. They are read from the form and not kept in React's state. `plain`: the button is not
 * the main thing to do on its screen.
 */
export function ActionForm({ submit, onSubmit, children, danger = false, plain = false }) {
  const [running, setRunning] = useState(false);
  const [error, setError] = useState(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  async function run(event) {
    event.preventDefault();
    if (running) return;
    const form = event.currentTarget;
    setRunning(true);
    setError(null);
    try {
      await onSubmit(Object.fromEntries(new FormData(form)));
    } catch (e) {
      if (mounted.current) setError(e);
    }
    if (mounted.current) setRunning(false);
  }
  return (
    <form onSubmit={run} autoComplete="off">
      {children}
      <ErrorNotice code={error?.message} detail={error?.detail} />
      <button type="submit" className={danger ? 'danger' : plain ? undefined : 'primary'} disabled={running} aria-busy={running}>
        {submit}
      </button>
    </form>
  );
}

/** Saves `text` as a file on the voter's computer. The browser makes the file; nothing is sent anywhere. */
export function saveFile(name, type, text) {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  URL.revokeObjectURL(url);
}

/** Bytes as text (N_e, digests, keys): shown whole, whatever their length. */
export const Code = ({ children }) => <code className="bytes">{children}</code>;

export function Time({ seconds }) {
  const format = useFormatter();
  const date = new Date(seconds * 1000);
  return <time dateTime={date.toISOString()}>{format.dateTime(date, { dateStyle: 'long', timeStyle: 'short' })}</time>;
}

/** Both PIN fields; `pins(values)` returns the PIN or throws when the two differ. */
export function PinFields() {
  const t = useTranslations('pin');
  return (
    <>
      <Field label={t('new')} hint={t('rules')} name="pin" type="password" autoComplete="new-password" required />
      <Field label={t('again')} name="again" type="password" autoComplete="new-password" required />
    </>
  );
}
export function pins({ pin, again }) {
  if (pin !== again) throw new Error('pins_differ');
  return pin;
}
