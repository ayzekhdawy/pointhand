// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Wizard step 5: connect AI tools and try PointHand once in Notepad. */

import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { IntegrationsList } from '../../../settings/components/IntegrationsList';
import { useI18n } from '../../../i18n';

export const TRY_IT_GOAL = 'Open Notepad and type: Hello from PointHand!';

export function ConnectStep() {
  const { t } = useI18n();
  const [tryState, setTryState] = useState<'idle' | 'started' | 'failed'>('idle');
  const [error, setError] = useState<string | null>(null);

  async function tryIt() {
    setError(null);
    try {
      await invoke('delegate_task', { goal: TRY_IT_GOAL });
      setTryState('started');
    } catch (e) {
      setTryState('failed');
      setError(String(e));
    }
  }

  return (
    <div className="flex flex-col gap-3 text-xs">
      <div className="flex flex-col gap-1">
        <strong>{t('connect.try')}</strong>
        <span>{t('connect.tryDesc')}</span>
        <button type="button" onClick={() => void tryIt()} disabled={tryState === 'started'}>
          {tryState === 'started' ? t('connect.running') : t('connect.tryButton')}
        </button>
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          {t('connect.fluid')}
        </span>
      </div>
      <div className="flex flex-col gap-1">
        <strong>{t('connect.tools')}</strong>
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          {t('connect.toolsDesc')}
        </span>
        <IntegrationsList compact />
      </div>
    </div>
  );
}
