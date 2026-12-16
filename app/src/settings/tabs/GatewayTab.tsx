// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Gateway tab - local gateway server settings.
 */

import { Section, NumberStepper, Toggle } from '../components';
import { SaveField } from '../components/SaveField';
import { configHelp } from '../configHelpers';
import type { RawAppConfig } from '../types';
import { useI18n } from '../../i18n';

interface GatewayTabProps {
  config: RawAppConfig;
  resyncToken: number;
  onSaved: (next: RawAppConfig) => void;
}

export function GatewayTab({ config, resyncToken, onSaved }: GatewayTabProps) {
  const { t } = useI18n();
  return (
    <>
      <Section heading={t('gateway.server')}>
        <SaveField
          section="gateway"
          fieldKey="enabled"
          label={t('gateway.enable')}
          helper={t(configHelp('gateway', 'enabled'))}
          initialValue={config.gateway.enabled}
          resyncToken={resyncToken}
          onSaved={onSaved}
          rightAlign
          render={(value, setValue) => (
            <Toggle checked={value} onChange={setValue} ariaLabel={t('gateway.enable')} />
          )}
        />
        <SaveField
          section="gateway"
          fieldKey="port"
          label={t('gateway.port')}
          helper={t(configHelp('gateway', 'port'))}
          initialValue={config.gateway.port}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper value={value} min={1024} max={65535} onChange={setValue} ariaLabel={t('gateway.portAria')} />
          )}
        />
      </Section>
    </>
  );
}