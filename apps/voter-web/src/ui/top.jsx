// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The bar at the top of the voter application, the panel and the verifier: what kind of software this is, and on the
// right the language and the theme. The texts are the application's own (`app` in its messages).

import { useEffect, useState } from 'react';
import { useTranslations } from 'use-intl';
import { useLanguage } from './i18n.jsx';
import { isDark, onDeviceChange, setDark } from './theme.mjs';

export function Top() {
  const t = useTranslations('app');
  const { language, choose } = useLanguage();
  return (
    <header className="top">
      <div className="research" role="note">
        {t('unaudited')}
      </div>
      <div className="look">
        <span role="group" aria-label={t('language')}>
          {['tr', 'en'].map((l) => (
            <button key={l} type="button" lang={l} aria-pressed={language === l} onClick={() => choose(l)}>
              {t(`language_${l}`)}
            </button>
          ))}
        </span>
        <ThemeSwitch />
      </div>
    </header>
  );
}

/** On is dark. The static file cannot know the theme, so the switch learns it after the page has loaded. */
function ThemeSwitch() {
  const t = useTranslations('app');
  const [dark, show] = useState(false);
  useEffect(() => {
    const read = () => show(isDark());
    read();
    return onDeviceChange(read);
  }, []);
  return (
    <button
      type="button"
      role="switch"
      className="switch"
      aria-checked={dark}
      onClick={() => {
        setDark(!dark);
        show(!dark);
      }}
    >
      {t('dark_theme')}
    </button>
  );
}
