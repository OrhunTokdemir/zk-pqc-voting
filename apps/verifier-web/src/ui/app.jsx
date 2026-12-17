// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { LanguageProvider, useLanguage } from '../../../voter-web/src/ui/i18n.jsx';
import { Verify } from './verify.jsx';
import en from '../../messages/en.json';
import tr from '../../messages/tr.json';

const MESSAGES = { tr, en };

export default function App() {
  return (
    <LanguageProvider messages={MESSAGES}>
      <Frame />
    </LanguageProvider>
  );
}

function Frame() {
  const t = useTranslations('app');
  const { language, choose } = useLanguage();
  return (
    <>
      <div className="research" role="note">
        {t('unaudited')}
      </div>
      <Verify />
      <footer>
        <span>{t('project')}</span>
        <span>
          {['tr', 'en'].map((l) => (
            <button key={l} type="button" className="link" lang={l} aria-pressed={language === l} onClick={() => choose(l)}>
              {t(`language_${l}`)}
            </button>
          ))}
        </span>
      </footer>
    </>
  );
}
