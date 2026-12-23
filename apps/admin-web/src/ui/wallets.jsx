// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useFormatter, useTranslations } from 'use-intl';
import { useLanguage } from '../../../voter-web/src/ui/i18n.jsx';
import { Code, Notice, Screen, Time } from '../../../voter-web/src/ui/parts.jsx';
import { amount } from '../core/amounts.mjs';
import { useLive } from './panel.jsx';
import { Facts, Loading } from './pieces.jsx';

/** An amount with its unit; what the node did not answer is said to be unknown, not zero. */
function Money({ value, unit }) {
  const t = useTranslations('wallets');
  const { language } = useLanguage();
  if (value === null) return t('unknown');
  const { value: number, name } = amount(value, unit);
  return (
    <span className="money">
      {language === 'tr' ? number.replace('.', ',') : number} {name}
    </span>
  );
}

/** The accounts that pay for publishing: public addresses and balances, never a key. */
export function Wallets() {
  const t = useTranslations('wallets');
  const format = useFormatter();
  // The server reads the nodes at most every 30 seconds.
  const live = useLive('/v1/admin/wallets', 30);
  const data = live.data;
  return (
    <Screen title={t('title')}>
      <p>{t('text')}</p>
      <Loading live={live} />
      {data?.wallets.length === 0 && <p>{t('none')}</p>}
      {data?.wallets.map((w) => (
        <section key={`${w.role}-${w.chain}`}>
          <h2>{t.has(`role_${w.role}`) ? t(`role_${w.role}`) : w.role}</h2>
          {w.low && <Notice kind="warning">{t('low')}</Notice>}
          <Facts
            rows={[
              [t('network'), `${w.chain} (${w.profile})`],
              [t('address'), <Code key="a">{w.address}</Code>],
              [t('balance'), <Money key="b" value={w.balance} unit={w.chain} />],
              ...(w.credit === null ? [] : [[t('credit'), <Money key="c" value={w.credit} unit="credit" />]]),
              ...(w.nonce === null ? [] : [[t('nonce'), format.number(w.nonce)]]),
              [t('reported'), <Time key="r" seconds={w.reported_at} />],
            ]}
          />
        </section>
      ))}
      {data && (
        <>
          <h2>{t('contracts', { profile: data.eth_profile })}</h2>
          {data.contracts.length === 0 ? (
            <p>{t('no_contracts')}</p>
          ) : (
            <Facts rows={data.contracts.map((c) => [c.name, <Code key={c.name}>{c.address}</Code>])} />
          )}
          <Facts rows={[[t('gas_price'), <Money key="g" value={data.gas_price} unit="gas" />]]} />
          <h2>{t('transactions')}</h2>
          {data.transactions.length === 0 ? (
            <p>{t('no_transactions')}</p>
          ) : (
            <div className="scroll">
              <table>
                <thead>
                  <tr>
                    <th scope="col">{t('hash')}</th>
                    <th scope="col" className="number">{t('block')}</th>
                    <th scope="col" className="number">{t('fee')}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.transactions.map((x) => (
                    <tr key={x.hash}>
                      <td><Code>{x.hash}</Code></td>
                      <td className="number">{format.number(x.block)}</td>
                      <td className="number"><Money value={x.fee} unit="ethereum" /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <small>
            {t('read_at')}: <Time seconds={data.read_at} />
          </small>
        </>
      )}
    </Screen>
  );
}
