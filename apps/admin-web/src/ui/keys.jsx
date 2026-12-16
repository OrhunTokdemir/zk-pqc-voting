// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { Code, Notice, Screen, Time } from '../../../voter-web/src/ui/parts.jsx';
import { useLive, usePanel } from './panel.jsx';
import { Facts, Loading } from './pieces.jsx';

/** The public keys' fingerprints, to compare by eye with what the key holders publish. */
export function Keys() {
  const t = useTranslations('keys');
  const { session } = usePanel();
  const live = useLive('/v1/admin/keys', 30);
  const keys = live.data;
  return (
    <Screen title={t('title')}>
      <p>{t('text')}</p>
      <Loading live={live} />
      {keys && keys.admin !== session.admin_key && <Notice kind="danger">{t('other_admin')}</Notice>}
      {keys && (
        <Facts
          rows={[
            ...['admin', 'e_devlet', 'server'].map((who) => [t(who), <Code key={who}>{keys[who]}</Code>]),
            [t('ohttp'), keys.ohttp ? <Code key="ohttp">{keys.ohttp.sha256}</Code> : t('unreachable')],
            ...(keys.ohttp ? [[t('not_after'), <Time key="after" seconds={keys.ohttp.not_after} />]] : []),
          ]}
        />
      )}
    </Screen>
  );
}
