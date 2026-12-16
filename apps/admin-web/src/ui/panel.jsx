// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The session with `admin-cli panel` and the requests of all screens. The browser holds a session cookie
// that scripts cannot read, and nothing else: the key and its password are in the terminal's process.

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { ask, loginToken } from '../core/api.mjs';

/** Seconds between two refreshes of what is on the screen. */
const REFRESH = 5;

const PanelContext = createContext(null);
/** `{ session, error, ask, logout }`; `session` is `undefined` while unknown and `null` without one. */
export const usePanel = () => useContext(PanelContext);

/** Calls `run` every `seconds` while the page is visible, and at once when it becomes visible again. */
function useWhileVisible(run, seconds) {
  const latest = useRef(run);
  latest.current = run;
  useEffect(() => {
    const tick = () => document.visibilityState === 'visible' && latest.current();
    const timer = setInterval(tick, seconds * 1000);
    document.addEventListener('visibilitychange', tick);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', tick);
    };
  }, [seconds]);
}

export function PanelProvider({ children }) {
  const [session, setSession] = useState(undefined);
  const [error, setError] = useState(null);

  /** Like `ask`; an answer that says the session is over brings the login screen back. */
  const askPanel = useCallback(async (path, options) => {
    try {
      return await ask(path, options);
    } catch (e) {
      if (e.message === 'unauthorized') setSession(null);
      throw e;
    }
  }, []);

  useEffect(() => {
    const token = loginToken(location.hash);
    // The token works once; it must not stay in the address or the history either. The entry's state stays:
    // without it Next.js would load the whole page again on every "back".
    if (location.hash) history.replaceState(history.state, '', location.pathname);
    (token ? ask('/v1/local/session', { body: { token } }) : ask('/v1/local/session')).then(setSession, (e) => {
      setSession(null);
      // Without a link, "no session" is the ordinary start and no error.
      if (token || e.message !== 'unauthorized') setError(token && e.message === 'unauthorized' ? { message: 'link_used' } : e);
    });
  }, []);

  // A new link opened in this tab changes only the part after `#`: the page is not loaded again by itself.
  useEffect(() => {
    const opened = () => loginToken(location.hash) && location.reload();
    addEventListener('hashchange', opened);
    return () => removeEventListener('hashchange', opened);
  }, []);

  const refreshSession = useCallback(
    () => askPanel('/v1/local/session', { background: true }).then(setSession, () => {}),
    [askPanel],
  );
  useWhileVisible(() => session && refreshSession(), REFRESH);

  const value = useMemo(
    () => ({
      session,
      error,
      ask: askPanel,
      refreshSession,
      async logout() {
        await ask('/v1/local/logout', { body: {} }).catch(() => {});
        setSession(null);
      },
    }),
    [session, error, askPanel, refreshSession],
  );
  return <PanelContext value={value}>{children}</PanelContext>;
}

/**
 * The answer of `GET path`, kept fresh while the page is visible. `path` may be `null`: nothing is asked.
 *
 * The first request counts as use of the session, the repeated ones do not. After a failed refresh the last
 * answer stays on the screen next to the error.
 */
export function useLive(path, seconds = REFRESH) {
  const { ask: askPanel } = usePanel();
  const [state, setState] = useState({ path: null, data: null, error: null });
  const asked = useRef(0);
  const load = useCallback(
    async (background) => {
      if (!path) return;
      // Answers may overtake each other; only the latest question's answer counts.
      const turn = ++asked.current;
      const [data, error] = await askPanel(path, { background }).then((d) => [d, null], (e) => [null, e]);
      if (turn === asked.current) setState((s) => ({ path, data: data ?? (s.path === path ? s.data : null), error }));
    },
    [path, askPanel],
  );
  useEffect(() => {
    void load(false);
    return () => {
      asked.current++;
    };
  }, [load]);
  useWhileVisible(() => load(true), seconds);
  const refresh = useCallback(() => load(false), [load]);
  return { data: state.path === path ? state.data : null, error: state.error, refresh };
}
