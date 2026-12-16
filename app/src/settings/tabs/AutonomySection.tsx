// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Agent → Autonomy: Fluid (default) just does the task, with a
 * live caption and every action logged; Careful asks before every sensitive
 * action. Touching the mouse or keyboard pauses either; double Escape stops.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';
import {
  FLUID,
  toAlwaysAsk,
  toAutonomy,
  type AlwaysAskKey,
  type Autonomy,
  type AutonomyMode,
} from '../../hooks/useAutonomy';
import { type MessageKey, useI18n } from '../../i18n';

export const ALWAYS_ASK_COPY: { key: AlwaysAskKey; label: MessageKey }[] = [
  { key: 'messages', label: 'autonomy.ask.messages' },
  { key: 'shell', label: 'autonomy.ask.shell' },
  { key: 'delete', label: 'autonomy.ask.delete' },
  { key: 'outside_files', label: 'autonomy.ask.outside_files' },
  { key: 'stop_programs', label: 'autonomy.ask.stop_programs' },
  { key: 'private_files', label: 'autonomy.ask.private_files' },
  { key: 'open_apps', label: 'autonomy.ask.open_apps' },
  { key: 'sensitive', label: 'autonomy.ask.sensitive' },
];

export const AUTONOMY_COPY: { mode: AutonomyMode; title: MessageKey; detail: MessageKey }[] = [
  {
    mode: 'fluid',
    title: 'autonomy.fluid',
    detail: 'autonomy.fluidDetail',
  },
  {
    mode: 'careful',
    title: 'autonomy.careful',
    detail: 'autonomy.carefulDetail',
  },
];

export function AutonomySection() {
  const { t } = useI18n();
  const [autonomy, setAutonomy] = useState<Autonomy>(FLUID);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<Autonomy>('get_autonomy'))
      .then((a) => {
        if (live && a) setAutonomy(toAutonomy(a));
      })
      .catch(() => undefined)
      .finally(() => {
        if (live) setLoaded(true);
      });
    return () => {
      live = false;
    };
  }, []);

  async function save(next: Autonomy) {
    try {
      const saved = await invoke<Autonomy>('set_autonomy', { autonomy: next });
      setAutonomy(toAutonomy(saved ?? next));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  function build(mode: AutonomyMode, always: Autonomy['always_ask']): Autonomy {
    const on = toAlwaysAsk(always);
    return on ? { mode, always_ask: on } : { mode };
  }

  async function choose(mode: AutonomyMode) {
    await save(build(mode, autonomy.always_ask));
  }

  async function toggle(key: AlwaysAskKey, on: boolean) {
    await save(build(autonomy.mode, { ...(autonomy.always_ask ?? {}), [key]: on }));
  }

  return (
    <Section heading={t('autonomy.heading')}>
      <div className="flex flex-col gap-2" role="radiogroup" aria-label={t('autonomy.heading')}>
        {AUTONOMY_COPY.map((c) => (
          <label key={c.mode} className="flex items-start gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
            <input
              type="radio"
              name="autonomy"
              checked={autonomy.mode === c.mode}
              disabled={!loaded}
              onChange={() => void choose(c.mode)}
            />
            <span className="flex flex-col">
              <span className="font-medium">{t(c.title)}</span>
              <span style={{ color: 'var(--ph-color-text-secondary)' }}>{t(c.detail)}</span>
            </span>
          </label>
        ))}
        {autonomy.mode === 'fluid' ? (
          <fieldset className="flex flex-col gap-1 text-xs mt-1" style={{ color: 'var(--ph-color-text)' }}>
            <legend className="font-medium">{t('autonomy.alwaysAsk')}</legend>
            {ALWAYS_ASK_COPY.map((c) => (
              <label key={c.key} className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={autonomy.always_ask?.[c.key] === true}
                  disabled={!loaded}
                  onChange={(e) => void toggle(c.key, e.target.checked)}
                />
                <span>{t(c.label)}</span>
              </label>
            ))}
          </fieldset>
        ) : null}
        {error ? (
          <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
