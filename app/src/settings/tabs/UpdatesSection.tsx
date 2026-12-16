// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → About → Updates: check now, "Update and restart" (refused while
 * a task is unfinished). The Microsoft Store copy is updated by the Store.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import { Section } from '../components';

export const UPDATE_EVENT = 'pointhand://update';

export interface UpdateStatus {
  channel: 'direct' | 'store';
  configured: boolean;
  available: string | null;
  notes: string | null;
  busy: boolean;
}

export function UpdatesSection() {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    Promise.resolve()
      .then(() => listen<Partial<UpdateStatus> & { error?: string }>(UPDATE_EVENT, (e) => {
        const p = e.payload ?? {};
        if (typeof p.error === 'string') setError(p.error);
        else if (p.channel) setStatus(p as UpdateStatus);
      }))
      .then((u) => {
        if (live) unlisten = u;
        else u?.();
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, []);

  async function check() {
    setChecking(true);
    setError(null);
    setMessage(null);
    try {
      const s = await invoke<UpdateStatus>('update_check');
      setStatus(s);
      if (s?.configured && !s.available) setMessage('PointHand is up to date.');
    } catch (e) {
      setError(String(e));
    } finally {
      setChecking(false);
    }
  }

  async function install() {
    setInstalling(true);
    setError(null);
    try {
      await invoke('update_install');
    } catch (e) {
      setError(String(e));
      setInstalling(false);
    }
  }

  return (
    <Section heading="Updates">
      <div className="flex flex-col gap-1 text-xs" aria-label="Updates">
        {status?.channel === 'store' ? (
          <span>The Microsoft Store keeps this copy of PointHand up to date.</span>
        ) : status && !status.configured ? (
          <span>This build does not update itself. Get new versions from the PointHand releases page.</span>
        ) : (
          <span>PointHand checks for updates when it starts and once a day.</span>
        )}
        {status?.available ? (
          <>
            <span role="status">PointHand {status.available} is ready.</span>
            {status.notes ? <span style={{ color: 'var(--ph-color-text-secondary)' }}>{status.notes.slice(0, 400)}</span> : null}
            {status.busy ? <span>A task is still running. Updating waits until it finishes.</span> : null}
            <button
              type="button"
              className="self-start px-2 py-1 rounded-md cursor-pointer bg-primary text-neutral"
              disabled={installing || status.busy}
              onClick={() => void install()}
            >
              {installing ? 'Updating…' : 'Update and restart'}
            </button>
          </>
        ) : null}
        {status?.channel !== 'store' ? (
          <button
            type="button"
            className="self-start px-2 py-1 rounded-md cursor-pointer border border-surface-border"
            disabled={checking}
            onClick={() => void check()}
          >
            {checking ? 'Checking…' : 'Check for updates'}
          </button>
        ) : null}
        {message ? <span role="status">{message}</span> : null}
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
