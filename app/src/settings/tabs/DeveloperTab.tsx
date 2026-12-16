// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Developer tab: the Developer mode master switch (off by default) and the
 * individual relaxations it reveals. Each is off by default, saved for this
 * Windows user, logged in the command log, and applies to the app, the MCP
 * server and the Full Access add-on. Turning the master switch off restores
 * every default at once.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';
import { DEV_OFF, toDevMode, type DevMode, type DevSwitches } from '../../hooks/useDevMode';

export const DEV_SWITCH_COPY: { key: keyof DevSwitches; title: string; detail: string }[] = [
  {
    key: 'allow_elevation',
    title: 'Allow administrator rights (ask first)',
    detail: 'RunAs, runas, gsudo and sudo ask you first instead of being refused. The Windows UAC prompt itself is still yours to answer; PointHand never touches it.',
  },
  {
    key: 'shell_deletes',
    title: 'Delete files without asking',
    detail: 'Shell deletes run without a confirmation card. Windows folders and private data such as .ssh stay refused.',
  },
  {
    key: 'package_installs',
    title: 'Install pip and npm packages without asking',
    detail: 'pip install, npm install (also outside your PointHand folders), npm -g and pnpm/yarn global run without asking. winget, msiexec and other installers still ask.',
  },
  {
    key: 'live_screen_default',
    title: 'Live screen on by default',
    detail: 'The live screen is on while tasks run, unless you turned it off yourself in Settings → Agent.',
  },
  {
    key: 'no_countdown',
    title: 'No 3-second wait on Allow',
    detail: 'The Allow button on confirmation cards works at once.',
  },
  {
    key: 'relax_allow_list',
    title: 'Ask for apps outside the allowed apps',
    detail: 'Apps outside your allowed apps ask first instead of being refused. Elevated windows, password fields and sign-in prompts stay refused.',
  },
  {
    key: 'fluid_payments',
    title: 'Pay and bank without asking (Fluid)',
    detail: 'In Fluid mode, payment and banking windows, pay/buy/transfer buttons and card fields run without a confirmation card.',
  },
  {
    key: 'elevation_no_card',
    title: 'No card for administrator rights (Fluid)',
    detail: 'With administrator rights allowed, Fluid mode skips PointHand\'s card. The Windows UAC prompt still asks you.',
  },
];

const hint = { color: 'var(--ph-color-text-secondary)' };

export function DeveloperTab() {
  const [mode, setMode] = useState<DevMode>(DEV_OFF);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    invoke<DevMode>('get_dev_mode')
      .then((m) => {
        if (live) setMode(toDevMode(m));
      })
      .catch(() => undefined)
      .finally(() => {
        if (live) setLoaded(true);
      });
    return () => {
      live = false;
    };
  }, []);

  async function save(next: DevMode) {
    try {
      const saved = await invoke<DevMode>('set_dev_mode', { mode: next });
      setMode(toDevMode(saved ?? next));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <Section heading="Developer mode">
        <div className="flex flex-col gap-2">
          <div
            role="note"
            className="text-xs p-2 rounded-md"
            style={{ color: 'var(--ph-color-warning)', background: 'rgb(var(--ph-rgb-warning) / 0.1)' }}
          >
            Developer mode loosens PointHand's safety rules. Only turn it on if you understand each switch below; an agent following bad instructions could do more without asking you. Every relaxation is written to the command log, and the minibar shows a Developer mode badge while any switch is on.
          </div>
          <label className="flex items-center gap-2 text-xs font-medium" style={{ color: 'var(--ph-color-text)' }}>
            <input
              type="checkbox"
              role="switch"
              aria-checked={mode.enabled}
              checked={mode.enabled}
              disabled={!loaded}
              onChange={(e) => void save(e.target.checked ? { ...mode, enabled: true } : DEV_OFF)}
            />
            Developer mode
          </label>
          <span className="text-xs" style={hint}>
            Off by default. Turning it off switches everything below off and restores the normal rules at once.
          </span>
        </div>
      </Section>
      {mode.enabled ? (
        <Section heading="Relaxations">
          <div className="flex flex-col gap-3">
            {DEV_SWITCH_COPY.map((s) => (
              <label key={s.key} className="flex items-start gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
                <input
                  type="checkbox"
                  role="switch"
                  aria-checked={mode.switches[s.key]}
                  checked={mode.switches[s.key]}
                  onChange={(e) => void save({ ...mode, switches: { ...mode.switches, [s.key]: e.target.checked } })}
                />
                <span className="flex flex-col">
                  <span className="font-medium">{s.title}</span>
                  <span style={hint}>{s.detail}</span>
                </span>
              </label>
            ))}
          </div>
        </Section>
      ) : null}
      {error ? (
        <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>
          {error}
        </span>
      ) : null}
    </div>
  );
}
