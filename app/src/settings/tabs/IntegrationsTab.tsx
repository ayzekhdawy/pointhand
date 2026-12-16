// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Settings → Integrations: use PointHand from Claude, Cursor, VS Code and others. */

import { Section } from '../components';
import { IntegrationsList } from '../components/IntegrationsList';

export function IntegrationsTab() {
  return (
    <Section heading="Connect your AI tools">
      <div className="flex flex-col gap-2 text-xs">
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          Your AI tools can then see and use your desktop through PointHand, with the same allowed apps, refusals and Escape to stop.
        </span>
        <IntegrationsList />
      </div>
    </Section>
  );
}
