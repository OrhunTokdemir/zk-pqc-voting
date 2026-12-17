// SPDX-License-Identifier: MIT OR Apache-2.0

import '../../voter-web/app/globals.css';
import './verifier.css';

export const metadata = {
  title: 'Doğrulayıcı / Verifier — zk-pqc-voting',
  description: 'Denetlenmemiş araştırma kodu / Unaudited research code',
  referrer: 'no-referrer',
  robots: { index: false, follow: false },
};

export default function Layout({ children }) {
  // The language the static file is built in; the page changes it with the reader's choice.
  return (
    <html lang="tr" suppressHydrationWarning>
      <body>{children}</body>
    </html>
  );
}
