// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// A signature with a button (docs/decisions.md, "Faz 10"). `admin-cli panel` fetches and checks the content
// and shows it here; the button sends back only a one-use number. What is signed was decided before this
// window drew it, and no answer of this page can change it.

import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import { useTranslations } from 'use-intl';
import { useLanguage } from '../../../voter-web/src/ui/i18n.jsx';
import { Code, ErrorNotice, Notice, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { usePanel } from './panel.jsx';
import { Portrait } from './pieces.jsx';

/** Milliseconds between two questions how far the checks are. */
const POLL = 500;

const SignContext = createContext(null);

/**
 * Holds the signing window of the screen inside it. The window does not belong to the button that opened it: the screen
 * refreshes by itself, and once the signature has arrived it has no such button any more. The window stays until the
 * person has read how it went and closes it.
 */
export function SignProvider({ children }) {
  const [signing, setSigning] = useState(null);
  return (
    <SignContext value={setSigning}>
      {children}
      {signing && (
        <SignDialog
          kind={signing.kind}
          id={signing.id}
          notice={signing.notice}
          onClose={(signed) => {
            setSigning(null);
            if (signed) signing.onSigned();
          }}
        />
      )}
    </SignContext>
  );
}

/**
 * The button that opens the window for one signature.
 *
 * @param kind      `election`, `preparation-end`, `voting-root` or `result`
 * @param notice    for `preparation-end`: minutes from now until the new end
 * @param onSigned  called when the window is closed after the signature was sent
 */
export function SignButton({ kind, id, notice, onSigned, danger = false }) {
  const t = useTranslations('sign');
  const open = useContext(SignContext);
  return (
    <button type="button" className={danger ? 'danger' : 'primary'} onClick={() => open({ kind, id, notice, onSigned })}>
      {t(`open_${kind}`)}
    </button>
  );
}

function SignDialog({ kind, id, notice, onClose }) {
  const t = useTranslations('sign');
  const { language } = useLanguage();
  const { ask, refreshSession } = usePanel();
  const dialog = useRef(null);
  // `{ state: 'working' | 'ready' | 'refused' }` from the local server, then 'sending' | 'signed' | 'failed' | 'gone'.
  const [view, setView] = useState({ state: 'working' });
  const [locked, setLocked] = useState(false);
  const [error, setError] = useState(null);
  // The end of a half-sent early end; it has to be signed again with the very same time.
  const [run, setRun] = useState({ turn: 0, endsAt: null });

  useEffect(() => {
    dialog.current.showModal();
  }, []);

  useEffect(() => {
    let timer;
    let stopped = false;
    const failed = (e) => !stopped && (setError(e), setView({ state: 'stopped' }));
    async function look(number) {
      const answer = await ask(`/v1/local/sign/${number}`);
      if (stopped) return;
      setView(answer);
      if (answer.state === 'working') timer = setTimeout(() => look(number).catch(failed), POLL);
    }
    setView({ state: 'working' });
    setError(null);
    setLocked(false);
    const endsAt = run.endsAt ?? (notice && Math.floor(Date.now() / 1000) + notice * 60);
    ask(`/v1/local/sign/${kind}/${id}/prepare`, { body: { lang: language, ...(endsAt && { ends_at: endsAt }) } })
      .then(({ number }) => !stopped && look(number))
      .catch(failed);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [run]);

  const again = useCallback((endsAt = null) => setRun((r) => ({ turn: r.turn + 1, endsAt })), []);

  async function confirm() {
    const shown = view;
    setView({ state: 'sending' });
    setError(null);
    try {
      const answer = await ask('/v1/local/sign/confirm', { body: { confirmation: shown.confirmation } });
      setLocked(answer.state === 'locked');
      // Still the same content and the same number: only the key was missing.
      setView(answer.state === 'locked' ? shown : answer);
    } catch (e) {
      // It may or may not have arrived. The number works once, so asking again cannot sign twice.
      setError(e);
      setView({ state: 'gone' });
    }
    void refreshSession();
  }

  const signed = view.state === 'signed';
  return (
    <dialog
      ref={dialog}
      className="sign"
      aria-labelledby="sign-title"
      onClose={() => onClose(signed)}
      // While the signature is on its way its outcome must be seen.
      onCancel={(event) => view.state === 'sending' && event.preventDefault()}
    >
      <h2 id="sign-title">{t(`title_${kind}`)}</h2>
      <div aria-live="polite">
        {view.state === 'working' && <Progress progress={view.progress} />}
        {view.state === 'sending' && <p>{t('sending')}</p>}
        {signed && <Notice kind="success">{t(`signed_${kind}`)}</Notice>}
      </div>
      <ErrorNotice code={error?.message} detail={error?.detail} />
      {view.state === 'refused' && (
        <Notice kind="danger" title={t('refused')}>
          {view.message}
        </Notice>
      )}
      {view.state === 'gone' && <Notice kind="warning">{t('gone')}</Notice>}
      {view.state === 'failed' && (
        <Notice kind="danger" title={t(view.half ? 'half' : 'failed')}>
          {view.message}
        </Notice>
      )}
      {view.state === 'ready' && <Review view={view} locked={locked} confirm={confirm} />}
      <p className="actions">
        {['refused', 'gone', 'failed', 'stopped'].includes(view.state) && (
          <button type="button" className="primary" onClick={() => again(view.ends_at ?? null)}>
            {t('again')}
          </button>
        )}
        {view.state !== 'sending' && (
          <button type="button" onClick={() => dialog.current.close()}>
            {t(signed ? 'close' : 'cancel')}
          </button>
        )}
      </p>
    </dialog>
  );
}

/** How far the checks are. Verifying a result takes long and says what it is at. */
function Progress({ progress }) {
  const t = useTranslations('sign');
  if (progress?.step === 'downloading') {
    return (
      <p>
        {t('downloading', { done: progress.done, files: progress.files })}
        <progress max={Math.max(1, progress.files)} value={progress.done} />
      </p>
    );
  }
  if (progress?.step === 'verifying') {
    return (
      <p>
        {t('verifying')}
        {progress.last && <small className="detail">{progress.last}</small>}
      </p>
    );
  }
  return <p>{t('checking')}</p>;
}

/** The content, as the terminal would print it, and the button that signs it. */
function Review({ view, locked, confirm }) {
  const t = useTranslations('sign');
  const left = view.until - useNow(1);
  if (left <= 0) return <Notice kind="warning">{t('run_out')}</Notice>;
  return (
    <>
      <p>{t('read')}</p>
      <div className="content">
        {view.lines.map((line, i) => (
          <p key={i} className={`line ${line.kind} level-${line.level}`}>
            {line.label && <span className="label">{line.label}</span>}
            <span>{line.text}</span>
          </p>
        ))}
      </div>
      {view.images.length > 0 && (
        <ul className="pictures">
          {view.images.map((image) => (
            <li key={image.number}>
              <Portrait data={image.data} />
              {t('picture', { number: image.number, name: image.name })}
            </li>
          ))}
        </ul>
      )}
      {locked && <Notice kind="warning">{t('locked')}</Notice>}
      <button type="button" className={view.kind === 'preparation-end' ? 'danger' : 'primary'} onClick={confirm}>
        {t(`confirm_${view.kind}`)}
      </button>
      <small className="left">{t('left', { minutes: Math.ceil(left / 60) })}</small>
      <details>
        <summary>{t('on_terminal')}</summary>
        <Code>{view.command}</Code>
      </details>
    </>
  );
}
