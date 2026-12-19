// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// Parts of a manifest, as a draft and a published election both show them.

import { useFormatter, useTranslations } from 'use-intl';
import { PROFILES, profileOf } from '../core/draft.mjs';
import { PROVINCES } from '../core/provinces.mjs';
import { Facts, Portrait } from './pieces.jsx';

/** The choices in ballot order. `images` is absent where the pictures are not at hand. */
export function Ballot({ manifest, images }) {
  const t = useTranslations('manifest');
  return (
    <>
      <h2>{t('choices')}</h2>
      <ol className="choices">
        {manifest.candidates.map((c) => (
          <li key={c.number} className="candidate">
            {images && <Portrait data={images.find((i) => i.number === c.number)?.data} />}
            <div>
              <strong>
                {c.number}. {c.name}
              </strong>
              {c.description && <small className="description">{c.description}</small>}
            </div>
          </li>
        ))}
        {manifest.blank_vote && <li>{t('blank')}</li>}
      </ol>
    </>
  );
}

/** Who may vote, in words. */
export function Voters({ manifest }) {
  const t = useTranslations('manifest');
  const format = useFormatter();
  const { min_age: min, max_age: max, provinces } = manifest.voter_criteria;
  return (
    <Facts
      rows={[
        [t('age'), max === null ? t('age_from', { min }) : t('age_between', { min, max })],
        [t('provinces'), provinces.length === 0 ? t('provinces_all') : provinces.map((p) => `${PROVINCES[p - 1]} (${p})`).join(', ')],
        [t('most'), format.number(2 ** manifest.tree_depth)],
        ...profileRows(t, format, manifest),
      ]}
    />
  );
}

/** The proof profile and how it counts: BabyBear⁴ in groups (their size, once the server set it), BabyBear⁸ ballot by ballot. */
function profileRows(t, format, manifest) {
  const { key, group } = profileOf(manifest.proof_profile);
  const count =
    key === 'babybear8' ? t('count_recount') : group === null ? t('count_groups_server') : t('count_groups', { group: format.number(group) });
  return [
    [t('proof_profile'), PROFILES[key]],
    [t('count'), count],
  ];
}
