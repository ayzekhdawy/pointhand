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
import { FLUID, toAutonomy, type Autonomy, type AutonomyMode } from '../../hooks/useAutonomy';

export const AUTONOMY_COPY: { mode: AutonomyMode; title: string; detail: string }[] = [
  {
    mode: 'fluid',
    title: 'Fluid (recommended)',
    detail: 'PointHand just does the task and shows a short caption of each step. It only stops to ask before paying or banking, deleting something for good outside your PointHand folders, or using administrator rights. Every action is logged. Touch the mouse or keyboard to pause; press Escape twice to stop.',
  },
  {
    mode: 'careful',
    title: 'Careful',
    detail: 'PointHand asks before every sensitive step: sending, deleting, installing, changing files outside your PointHand folders and similar.',
  },
];

export function AutonomySection() {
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

  async function choose(mode: AutonomyMode) {
    try {
      const saved = await invoke<Autonomy>('set_autonomy', { autonomy: { mode } });
      setAutonomy(toAutonomy(saved ?? { mode }));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <Section heading="Autonomy">
      <div className="flex flex-col gap-2" role="radiogroup" aria-label="Autonomy">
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
              <span className="font-medium">{c.title}</span>
              <span style={{ color: 'var(--ph-color-text-secondary)' }}>{c.detail}</span>
            </span>
          </label>
        ))}
        {error ? (
          <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
