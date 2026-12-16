// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Developer mode as the app has it now: loaded once and kept current
 * through the pointhand://devmode event. Off until the app says otherwise.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface DevSwitches {
  allow_elevation: boolean;
  shell_deletes: boolean;
  package_installs: boolean;
  live_screen_default: boolean;
  no_countdown: boolean;
  relax_allow_list: boolean;
  fluid_payments: boolean;
  elevation_no_card: boolean;
}

export interface DevMode {
  enabled: boolean;
  switches: DevSwitches;
}

export const DEV_SWITCHES_OFF: DevSwitches = {
  allow_elevation: false,
  shell_deletes: false,
  package_installs: false,
  live_screen_default: false,
  no_countdown: false,
  relax_allow_list: false,
  fluid_payments: false,
  elevation_no_card: false,
};

export const DEV_OFF: DevMode = { enabled: false, switches: DEV_SWITCHES_OFF };

export const DEVMODE_EVENT = 'pointhand://devmode';

/** A well-formed value from the app (anything missing is off). */
export function toDevMode(v: unknown): DevMode {
  if (!v || typeof v !== 'object') return DEV_OFF;
  const o = v as { enabled?: unknown; switches?: Record<string, unknown> };
  const s = o.switches ?? {};
  const switches = { ...DEV_SWITCHES_OFF };
  for (const k of Object.keys(DEV_SWITCHES_OFF) as (keyof DevSwitches)[]) switches[k] = s[k] === true;
  return o.enabled === true ? { enabled: true, switches } : DEV_OFF;
}

/** Whether any relaxation applies now (the minibar badge). */
export function devActive(m: DevMode): boolean {
  return m.enabled && Object.values(m.switches).some(Boolean);
}

export function useDevMode(): DevMode {
  const [mode, setMode] = useState<DevMode>(DEV_OFF);
  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    Promise.resolve()
      .then(() => invoke<DevMode>('get_dev_mode'))
      .then((m) => {
        if (live) setMode(toDevMode(m));
      })
      .catch(() => undefined);
    Promise.resolve()
      .then(() => listen<DevMode>(DEVMODE_EVENT, (e) => setMode(toDevMode(e.payload))))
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
  return mode;
}
