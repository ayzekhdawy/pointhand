// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Settings → Agent → Allowed apps (the editor is shared with the wizard). */

import { Section } from '../components';
import { AllowedAppsEditor } from '../components/AllowedAppsEditor';
import { useI18n } from '../../i18n';

export function AllowedAppsSection() {
  const { t } = useI18n();
  return (
    <Section heading={t('apps.heading')}>
      <AllowedAppsEditor />
    </Section>
  );
}
