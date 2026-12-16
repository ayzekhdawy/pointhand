// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Settings → Integrations: use PointHand from Claude, Cursor, VS Code and others. */

import { Section } from '../components';
import { IntegrationsList } from '../components/IntegrationsList';
import { useI18n } from '../../i18n';

export function IntegrationsTab() {
  const { t } = useI18n();
  return (
    <Section heading={t('integrations.heading')}>
      <div className="flex flex-col gap-2 text-xs">
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          {t('integrations.intro')}
        </span>
        <IntegrationsList />
      </div>
    </Section>
  );
}
