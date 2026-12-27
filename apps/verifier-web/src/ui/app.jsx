// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { LanguageProvider } from '../../../voter-web/src/ui/i18n.jsx';
import { Top } from '../../../voter-web/src/ui/top.jsx';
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
  return (
    <>
      <Top />
      <Verify />
      <footer>
        <span>{t('project')}</span>
      </footer>
    </>
  );
}
