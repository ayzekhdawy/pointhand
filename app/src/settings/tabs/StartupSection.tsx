// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Settings → About → Start with Windows (off by default). */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section, Toggle } from '../components';

export function StartupSection() {
  const [on, setOn] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<boolean>('is_auto_start_enabled_command'))
      .then((v) => {
        if (live) setOn(Boolean(v));
      })
      .catch(() => {
        if (live) setOn(false);
      });
    return () => {
      live = false;
    };
  }, []);

  async function change(next: boolean) {
    setError(null);
    try {
      await invoke(next ? 'enable_auto_start_command' : 'disable_auto_start_command');
      setOn(next);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <Section heading="Start with Windows">
      <div className="flex flex-col gap-1 text-xs">
        <Toggle
          checked={on === true}
          onChange={(next) => void change(next)}
          ariaLabel="Start PointHand when I sign in to Windows"
        />
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          Off by default. When on, PointHand starts quietly in the tray after you sign in.
        </span>
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
