// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Autonomy (Settings → Agent): Fluid (default) or Careful, kept current
 * through the pointhand://autonomy event.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export type AutonomyMode = 'fluid' | 'careful';

/** R2 categories that keep their card in Fluid ("always ask"). */
export const ALWAYS_ASK_KEYS = [
  'messages',
  'shell',
  'delete',
  'outside_files',
  'stop_programs',
  'private_files',
  'open_apps',
  'sensitive',
] as const;
export type AlwaysAskKey = (typeof ALWAYS_ASK_KEYS)[number];
export type AlwaysAsk = Partial<Record<AlwaysAskKey, boolean>>;

export interface Autonomy {
  mode: AutonomyMode;
  /** Present only when at least one switch is on. */
  always_ask?: AlwaysAsk;
}

export const FLUID: Autonomy = { mode: 'fluid' };
export const CAREFUL: Autonomy = { mode: 'careful' };
export const AUTONOMY_EVENT = 'pointhand://autonomy';

/** The switches that are on, or undefined when none is. */
export function toAlwaysAsk(v: unknown): AlwaysAsk | undefined {
  if (!v || typeof v !== 'object') return undefined;
  const on: AlwaysAsk = {};
  for (const k of ALWAYS_ASK_KEYS) if ((v as Record<string, unknown>)[k] === true) on[k] = true;
  return Object.keys(on).length ? on : undefined;
}

/** Anything but an explicit "careful" is Fluid, the default. */
export function toAutonomy(v: unknown): Autonomy {
  const base = v && typeof v === 'object' && (v as { mode?: unknown }).mode === 'careful' ? CAREFUL : FLUID;
  const always = v && typeof v === 'object' ? toAlwaysAsk((v as { always_ask?: unknown }).always_ask) : undefined;
  return always ? { ...base, always_ask: always } : base;
}

export function useAutonomy(): Autonomy {
  // Careful until the app answers, so a card never skips its wait by accident.
  const [a, setA] = useState<Autonomy>(CAREFUL);
  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    Promise.resolve()
      .then(() => invoke<Autonomy>('get_autonomy'))
      .then((v) => {
        if (live && v) setA(toAutonomy(v));
      })
      .catch(() => undefined);
    Promise.resolve()
      .then(() => listen<Autonomy>(AUTONOMY_EVENT, (e) => setA(toAutonomy(e.payload))))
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
  return a;
}
