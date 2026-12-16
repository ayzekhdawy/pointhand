// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Agent → Shortcut: double-tap Ctrl (on by default) and one
 * optional extra shortcut. At least one stays on.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section, Toggle } from '../components';

export interface Hotkeys {
  double_ctrl: boolean;
  shortcut?: string | null;
}

export const SHORTCUT_OPTIONS: { value: string; label: string; warning?: string }[] = [
  { value: '', label: 'None' },
  { value: 'win+shift+space', label: 'Win + Shift + Space' },
  { value: 'ctrl+shift+space', label: 'Ctrl + Shift + Space' },
  {
    value: 'ctrl+space',
    label: 'Ctrl + Space',
    warning: 'Ctrl + Space switches the input method on some keyboards (Chinese, Japanese, Korean). PointHand would take it over.',
  },
];

const DEFAULT_HOTKEYS: Hotkeys = { double_ctrl: true, shortcut: null };

export function HotkeysSection() {
  const [value, setValue] = useState<Hotkeys>(DEFAULT_HOTKEYS);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<Hotkeys>('get_hotkeys'))
      .then((h) => {
        if (live && h) setValue(h);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  async function save(next: Hotkeys) {
    try {
      const saved = await invoke<Hotkeys>('set_hotkeys', { hotkeys: next });
      setValue(saved ?? next);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  const shortcut = value.shortcut ?? '';
  const warning = SHORTCUT_OPTIONS.find((o) => o.value === shortcut)?.warning;
  const onlyWayIn = !shortcut;

  return (
    <Section heading="Shortcut">
      <div className="flex flex-col gap-2 text-xs">
        <label className="flex items-center gap-2">
          <Toggle
            checked={value.double_ctrl}
            onChange={(next) => void save({ ...value, double_ctrl: next })}
            ariaLabel="Double-tap Ctrl to call PointHand"
          />
          Double-tap Ctrl
        </label>
        {value.double_ctrl && onlyWayIn ? (
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>
            To turn this off, pick another shortcut first.
          </span>
        ) : null}
        <label className="flex items-center gap-2">
          Extra shortcut
          <select
            aria-label="Extra shortcut"
            value={shortcut}
            onChange={(e) => void save({ ...value, shortcut: e.target.value || null })}
          >
            {SHORTCUT_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
        </label>
        {warning ? (
          <span role="note" style={{ color: 'var(--ph-color-warning, var(--ph-color-text-secondary))' }}>
            {warning}
          </span>
        ) : null}
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
