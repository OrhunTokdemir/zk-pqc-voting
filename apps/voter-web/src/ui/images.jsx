// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The candidates' pictures (docs/decisions.md, "Faz 10"). The worker hands out only pictures whose digest
// the manifest signs; everything else is drawn here. A picture never decides whether the voter can vote.

import { useEffect } from 'react';
import { useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';

/** Fetches the pictures of `election` when its screen opens, all of them at once. */
export function useCandidateImages(election) {
  const { loadImages } = useDevice();
  const wanted = Boolean(election && !election.changed_manifest && election.candidates.some((c) => c.image));
  useEffect(() => {
    if (wanted) void loadImages(election.id);
  }, [election?.id, wanted]);
}

/**
 * The picture of choice `vote`. Without one: the same neutral drawing for every candidate, so that a
 * missing picture says nothing about anyone; the blank vote has a mark of its own. The choice's name
 * always stands next to it, so a screen reader skips the picture.
 */
export function CandidateImage({ election, vote }) {
  const { images } = useDevice();
  const url = images[election.id]?.urls[vote];
  if (url) return <img className="portrait" src={url} alt="" />;
  return (
    <svg className="portrait" viewBox="0 0 64 64" aria-hidden="true">
      {election.candidates[vote] ? (
        <>
          <circle cx="32" cy="25" r="11" />
          <path d="M10 60c0-13 10-21 22-21s22 8 22 21z" />
        </>
      ) : (
        <rect x="18" y="14" width="28" height="36" rx="3" />
      )}
    </svg>
  );
}

/** Why a picture the manifest names is not shown: "no picture" and "a changed one" must not look the same. */
export function ImageProblem({ election, vote }) {
  const t = useTranslations('image');
  const { images } = useDevice();
  const loaded = images[election.id];
  if (!loaded || loaded.urls[vote] || !election.candidates[vote]?.image) return null;
  const problem = loaded.failed ? 'unavailable' : 'refused';
  return <small className={`image-problem ${problem}`}>{t(problem)}</small>;
}
