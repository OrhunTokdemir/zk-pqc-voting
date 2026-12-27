// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { createContext, useContext, useEffect, useMemo, useState } from 'react';
import { IntlProvider, useTranslations } from 'use-intl';

/** With the theme (theme.mjs) the only things the page itself stores: which language to show. */
const STORAGE_KEY = 'language';

const LanguageContext = createContext(null);
export const useLanguage = () => useContext(LanguageContext);

/** The stored choice, else the browser's language, else Turkish. Storage may be switched off. */
function preferred(messages) {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored in messages) return stored;
  } catch {
    // Shown in the browser's language.
  }
  return navigator.languages.map((l) => l.slice(0, 2)).find((l) => l in messages) ?? 'tr';
}

/**
 * @param messages  the application's texts by language, `{ tr, en }`
 * @param zone      the time zone of every shown time; without one, the browser's
 */
export function LanguageProvider({ messages, zone, children }) {
  // The static file is in Turkish; the choice is applied after it loads, so that both renders agree.
  const [language, setLanguage] = useState('tr');
  const [timeZone, setTimeZone] = useState(zone ?? 'Europe/Istanbul');
  useEffect(() => {
    setLanguage(preferred(messages));
    if (!zone) setTimeZone(Intl.DateTimeFormat().resolvedOptions().timeZone);
  }, []);
  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  const value = useMemo(
    () => ({
      language,
      choose(next) {
        setLanguage(next);
        try {
          localStorage.setItem(STORAGE_KEY, next);
        } catch {
          // Kept until the page is closed.
        }
      },
    }),
    [language],
  );
  return (
    <LanguageContext value={value}>
      <IntlProvider locale={language} messages={messages[language]} timeZone={timeZone}>
        {children}
      </IntlProvider>
    </LanguageContext>
  );
}

/** Turns an error code (src/core/errors.mjs, crates/wasm/src/error.rs) into a sentence. */
export function useErrorText() {
  const t = useTranslations('errors');
  return (code) => (t.has(code) ? t(code) : t('unknown', { code }));
}
