// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Instead of Next.js's own page, whose inline styles our Content-Security-Policy refuses.

export default function NotFound() {
  return (
    <main>
      <h1>Sayfa bulunamadı / Page not found</h1>
      <p>
        <a href="/">Doğrulayıcıya dön / Back to the verifier</a>
      </p>
    </main>
  );
}
