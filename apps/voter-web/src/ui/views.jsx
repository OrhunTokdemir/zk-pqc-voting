// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useEffect, useState } from 'react';

/**
 * The open screens, kept in memory. The browser's Back button works (each screen is a history entry), but
 * the entries hold only a depth: no election id gets into the address or the browser's history.
 *
 * Returns the list of screens (the last one is shown) and `go(view)`, which opens another.
 */
export function useViews(first) {
  const [views, setViews] = useState([first]);
  useEffect(() => {
    // An entry left by the page before a lock or a reload has no screen in this list: it shows the first.
    const back = ({ state }) => setViews((v) => v.slice(0, Math.max(1, Math.min(v.length, (state?.depth ?? 0) + 1))));
    addEventListener('popstate', back);
    return () => removeEventListener('popstate', back);
  }, []);
  function go(view) {
    history.pushState({ depth: views.length }, '');
    setViews([...views, view]);
  }
  return [views, go];
}
