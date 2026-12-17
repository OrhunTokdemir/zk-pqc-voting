// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { ActionForm, Code, Notice, Screen } from '../../../voter-web/src/ui/parts.jsx';
import { useLive, usePanel } from './panel.jsx';
import { Ballot, Voters } from './manifest.jsx';
import { Facts, Loading, Schedule } from './pieces.jsx';
import { SignButton } from './sign.jsx';

/** A draft: the whole content, the signature that publishes it, and throwing it away. */
export function Draft({ id, back, onBack, copy, openElection }) {
  const t = useTranslations('draft');
  const schedule = useTranslations('schedule');
  const { ask } = usePanel();
  // A draft does not change; it can only be published or thrown away from somewhere else.
  const draft = useLive(`/v1/admin/drafts/${id}`, 30);
  const manifest = draft.data?.manifest;
  return (
    <Screen title={manifest?.name ?? t('title')} back={back} onBack={onBack}>
      <Loading live={draft} />
      {manifest && (
        <>
          <Notice kind="warning" title={t('not_published')}>
            <p>{t('explain')}</p>
            <SignButton kind="election" id={id} onSigned={openElection} />
          </Notice>
          <Ballot manifest={manifest} images={draft.data.images} />
          <h2>{t('voters')}</h2>
          <Voters manifest={manifest} />
          <h2>{schedule('title')}</h2>
          <Schedule schedule={manifest.schedule} />
          <Facts rows={[[t('id'), <Code key="id">{id}</Code>]]} />
          <h2>{t('discard_title')}</h2>
          <p>{t('discard_text')}</p>
          <p>
            <button type="button" onClick={copy}>
              {t('copy')}
            </button>
          </p>
          <ActionForm
            danger
            submit={t('discard')}
            onSubmit={async () => {
              await ask(`/v1/admin/drafts/${id}/discard`, { body: {} });
              onBack();
            }}
          >
            <label className="check">
              <input type="checkbox" name="sure" required /> {t('discard_sure')}
            </label>
          </ActionForm>
        </>
      )}
    </Screen>
  );
}
