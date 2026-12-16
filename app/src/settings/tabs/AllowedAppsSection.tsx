// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Settings → Agent → Allowed apps (the editor is shared with the wizard). */

import { Section } from '../components';
import { AllowedAppsEditor } from '../components/AllowedAppsEditor';

export function AllowedAppsSection() {
  return (
    <Section heading="Allowed apps">
      <AllowedAppsEditor />
    </Section>
  );
}
