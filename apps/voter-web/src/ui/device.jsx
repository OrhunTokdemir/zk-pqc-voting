// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The screens' view of the device: one worker session for the page, what it last said, and the running
// operations. The secret and the PIN are never kept here; they go to the worker and are forgotten.

import { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import { createClient } from '../../../../crates/wasm/js/client.mjs';
import { createSession } from '../core/session.mjs';

const DeviceContext = createContext(null);
export const useDevice = () => useContext(DeviceContext);

// One session per page, made on first use in the browser. React may mount a component twice in
// development, and a second worker would be refused as a second tab.
let session = null;
const listeners = { event: () => {}, lock: () => {} };
function theSession() {
  session ??= createSession({
    connect: () =>
      createClient(new Worker('/voter/worker.mjs', { type: 'module' }), { onEvent: (e) => listeners.event(e) }),
    onLock: () => listeners.lock(),
  });
  return session;
}

const EMPTY = { elections: null, refused: 0 };

export function DeviceProvider({ children }) {
  const [status, setStatus] = useState(null);
  const [fatal, setFatal] = useState(null);
  const [list, setList] = useState(EMPTY);
  // Election id → { step, error }: what runs for it, or how the last operation ended.
  const [operations, setOperations] = useState({});
  // Counts locks: the screens are built anew after each, so that nothing typed or shown survives one.
  const [epoch, setEpoch] = useState(0);
  const [idle, setIdle] = useState(false);

  const refreshStatus = useCallback(async () => {
    try {
      setStatus(await theSession().call('status'));
      setFatal(null);
    } catch (e) {
      setFatal(e.message);
    }
  }, []);

  const forget = useCallback(() => {
    setList(EMPTY);
    setOperations({});
    setStatus(null);
    setEpoch((n) => n + 1);
    return refreshStatus();
  }, [refreshStatus]);

  useEffect(() => {
    listeners.event = ({ election, step }) =>
      setOperations((all) => ({ ...all, [election]: { step, error: null } }));
    listeners.lock = () => {
      setIdle(true);
      void forget();
    };
    // Typing and clicking keep the device unlocked.
    const touch = () => theSession().touch();
    addEventListener('pointerdown', touch);
    addEventListener('keydown', touch);
    void refreshStatus();
    return () => {
      removeEventListener('pointerdown', touch);
      removeEventListener('keydown', touch);
    };
  }, [forget, refreshStatus]);

  const value = useMemo(() => {
    const call = (op, ...args) => theSession().call(op, ...args);
    const replace = (view) =>
      setList((l) => ({ ...l, elections: l.elections?.map((e) => (e.id === view.id ? view : e)) ?? null }));
    return {
      status,
      fatal,
      epoch,
      idle,
      operations,
      ...list,
      call,
      refreshStatus,
      async loadElections() {
        setList(await call('elections'));
      },
      /** Runs `prepare`, `vote` or `resumeBallot`. It goes on when the voter looks at another screen. */
      async operate(op, id, ...args) {
        setOperations((all) => ({ ...all, [id]: { step: 'starting', error: null } }));
        let error = null;
        try {
          replace(await call(op, id, ...args));
        } catch (e) {
          error = e.message;
          // What was reached before the failure is stored; the screen shows that state.
          await call('election', id).then(replace, () => {});
        }
        setOperations((all) => ({ ...all, [id]: { step: null, error } }));
      },
      lock() {
        setIdle(false);
        theSession().lock();
        return forget();
      },
    };
  }, [status, fatal, epoch, idle, operations, list, refreshStatus, forget]);

  return <DeviceContext value={value}>{children}</DeviceContext>;
}
