// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → About → Help: report a problem with an AI response, and
 * prepare to uninstall (the Store build has no uninstaller hook, so this
 * runs the same cleanup the installer's uninstaller does).
 */

import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';

export const REPORT_URL =
  'https://github.com/ayzekhdawy/pointhand/issues/new?template=ai_response.yml';

export function HelpSection() {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function report() {
    setError(null);
    try {
      await invoke('open_url', { url: REPORT_URL });
    } catch (e) {
      setError(String(e));
    }
  }

  async function prepare() {
    setBusy(true);
    setError(null);
    try {
      await invoke('prepare_uninstall');
      setDone(true);
      setConfirming(false);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const muted = { color: 'var(--ph-color-text-secondary)' };

  return (
    <Section heading="Help">
      <div className="flex flex-col gap-2 text-xs">
        <div className="flex flex-col gap-1">
          <button type="button" onClick={() => void report()}>
            Report a problem with an AI response
          </button>
          <span style={muted}>
            Opens a form in your browser. Nothing is sent until you submit it; leave out keys and
            private screenshots.
          </span>
        </div>
        <div className="flex flex-col gap-1">
          {confirming ? (
            <div className="flex gap-2">
              <button type="button" disabled={busy} onClick={() => void prepare()}>
                {busy ? 'Removing…' : 'Remove and continue'}
              </button>
              <button type="button" disabled={busy} onClick={() => setConfirming(false)}>
                Cancel
              </button>
            </div>
          ) : (
            <button type="button" onClick={() => setConfirming(true)}>
              Prepare to uninstall
            </button>
          )}
          <span style={muted}>
            {done
              ? 'Done. You can now uninstall PointHand from Windows Settings → Apps.'
              : 'Removes your stored API keys, start with Windows, and PointHand from connected apps (Claude, Cursor, VS Code…). Settings and history are kept.'}
          </span>
        </div>
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
