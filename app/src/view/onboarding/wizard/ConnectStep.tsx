// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Wizard step 5: connect AI tools and try PointHand once in Notepad. */

import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { IntegrationsList } from '../../../settings/components/IntegrationsList';

export const TRY_IT_GOAL = 'Open Notepad and type: Hello from PointHand!';

export function ConnectStep() {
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
        <strong>Try it</strong>
        <span>PointHand opens Notepad and types a hello while you watch.</span>
        <button type="button" onClick={() => void tryIt()} disabled={tryState === 'started'}>
          {tryState === 'started' ? 'Running: watch Notepad' : 'Try it in Notepad'}
        </button>
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          PointHand works in Fluid mode: it just does the task and shows each step. Touch the mouse or keyboard to pause; press Escape twice to stop.
        </span>
      </div>
      <div className="flex flex-col gap-1">
        <strong>Use PointHand from your AI tools</strong>
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          Claude, Cursor, VS Code and others can drive PointHand too. More options in Settings → Integrations.
        </span>
        <IntegrationsList compact />
      </div>
    </div>
  );
}
