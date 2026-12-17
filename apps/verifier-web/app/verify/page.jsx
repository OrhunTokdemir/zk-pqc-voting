// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Where the voter application's link leads: `/verify#e=<election>&n=<N_e>`. The same page as `/`; what
// follows the `#` never reaches the site that serves it.

import App from '../../src/ui/app.jsx';

export default function Page() {
  return <App />;
}
