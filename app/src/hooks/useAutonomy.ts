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
export interface Autonomy {
  mode: AutonomyMode;
}

export const FLUID: Autonomy = { mode: 'fluid' };
export const CAREFUL: Autonomy = { mode: 'careful' };
export const AUTONOMY_EVENT = 'pointhand://autonomy';

/** Anything but an explicit "careful" is Fluid, the default. */
export function toAutonomy(v: unknown): Autonomy {
  return v && typeof v === 'object' && (v as { mode?: unknown }).mode === 'careful' ? CAREFUL : FLUID;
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
