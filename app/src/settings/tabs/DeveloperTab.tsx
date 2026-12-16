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
import { type MessageKey, useI18n } from '../../i18n';

export const DEV_SWITCH_COPY: { key: keyof DevSwitches; title: MessageKey; detail: MessageKey }[] = [
  {
    key: 'allow_elevation',
    title: 'dev.allow_elevation',
    detail: 'dev.allow_elevationDetail',
  },
  {
    key: 'shell_deletes',
    title: 'dev.shell_deletes',
    detail: 'dev.shell_deletesDetail',
  },
  {
    key: 'package_installs',
    title: 'dev.package_installs',
    detail: 'dev.package_installsDetail',
  },
  {
    key: 'live_screen_default',
    title: 'dev.live_screen_default',
    detail: 'dev.live_screen_defaultDetail',
  },
  {
    key: 'no_countdown',
    title: 'dev.no_countdown',
    detail: 'dev.no_countdownDetail',
  },
  {
    key: 'relax_allow_list',
    title: 'dev.relax_allow_list',
    detail: 'dev.relax_allow_listDetail',
  },
  {
    key: 'fluid_payments',
    title: 'dev.fluid_payments',
    detail: 'dev.fluid_paymentsDetail',
  },
  {
    key: 'elevation_no_card',
    title: 'dev.elevation_no_card',
    detail: 'dev.elevation_no_cardDetail',
  },
];

const hint = { color: 'var(--ph-color-text-secondary)' };

export function DeveloperTab() {
  const { t } = useI18n();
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
      <Section heading={t('dev.mode')}>
        <div className="flex flex-col gap-2">
          <div
            role="note"
            className="text-xs p-2 rounded-md"
            style={{ color: 'var(--ph-color-warning)', background: 'rgb(var(--ph-rgb-warning) / 0.1)' }}
          >
            {t('dev.warning')}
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
            {t('dev.mode')}
          </label>
          <span className="text-xs" style={hint}>
            {t('dev.offHelp')}
          </span>
        </div>
      </Section>
      {mode.enabled ? (
        <Section heading={t('dev.relaxations')}>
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
                  <span className="font-medium">{t(s.title)}</span>
                  <span style={hint}>{t(s.detail)}</span>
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
