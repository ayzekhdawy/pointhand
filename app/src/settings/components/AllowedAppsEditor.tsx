// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * The allowed-apps editor, shared by Settings → Agent and the first-run
 * wizard. Every app is allowed by default except the ones you turn off;
 * "Only these apps" flips it. Password managers and Windows sign-in and
 * security prompts are always off and cannot be turned on here.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useI18n } from '../../i18n';

export type AppsMode = 'all_except' | 'only';

export interface AllowedApps {
  mode: AppsMode;
  apps: string[];
}

interface AllowedAppsInfo {
  settings: AllowedApps;
  always_off: string[];
}

export const DEFAULT_ALLOWED_APPS: AllowedApps = { mode: 'all_except', apps: [] };

/** "C:\\Apps\\Slack.EXE" → "slack" (matches the backend). */
export function appName(raw: string): string {
  const base = raw.trim().split(/[\\/]/).pop() ?? '';
  return base.trim().toLowerCase().replace(/\.exe$/, '').trim();
}

const muted = { color: 'var(--ph-color-text-secondary)' };

export function AllowedAppsEditor({ onSaved }: { onSaved?: (next: AllowedApps) => void }) {
  const { t } = useI18n();
  const [value, setValue] = useState<AllowedApps>(DEFAULT_ALLOWED_APPS);
  const [alwaysOff, setAlwaysOff] = useState<string[]>([]);
  const [open, setOpen] = useState<string[]>([]);
  const [draft, setDraft] = useState('');
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<AllowedAppsInfo>('get_allowed_apps'))
      .then((info) => {
        if (!live || !info) return;
        if (info.settings) setValue(info.settings);
        setAlwaysOff(info.always_off ?? []);
      })
      .catch(() => undefined);
    Promise.resolve()
      .then(() => invoke<string[]>('list_open_apps'))
      .then((names) => {
        if (live && Array.isArray(names)) setOpen(names);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  async function save(next: AllowedApps) {
    try {
      const saved = await invoke<AllowedApps>('set_allowed_apps', { settings: next });
      const v = saved ?? next;
      setValue(v);
      setError(null);
      onSaved?.(v);
    } catch (e) {
      setError(String(e));
    }
  }

  function add(raw: string) {
    const name = appName(raw);
    if (!name) return;
    if (alwaysOff.includes(name)) {
      setError(t('apps.alwaysOffError', { name }));
      return;
    }
    setDraft('');
    if (value.apps.includes(name)) return;
    void save({ ...value, apps: [...value.apps, name] });
  }

  /** Switching to "only" starts from the apps open now; you trim it. */
  function chooseOnly() {
    if (open.length === 0) {
      setError(t('apps.openFirst'));
      return;
    }
    void save({ mode: 'only', apps: open });
  }

  function remove(name: string) {
    void save({ ...value, apps: value.apps.filter((a) => a !== name) });
  }

  const only = value.mode === 'only';
  const suggestions = open.filter((n) => !value.apps.includes(n));

  return (
    <div className="flex flex-col gap-2 text-xs">
      <div role="radiogroup" aria-label={t('apps.group')} className="flex flex-col gap-1">
        <label className="flex items-center gap-2">
          <input
            type="radio"
            name="apps-mode"
            checked={!only}
            onChange={() => void save({ mode: 'all_except', apps: [] })}
          />
          {t('apps.modeAll')}
        </label>
        <label className="flex items-center gap-2">
          <input
            type="radio"
            name="apps-mode"
            checked={only}
            onChange={() => chooseOnly()}
          />
          {t('apps.modeOnly')}
        </label>
      </div>

      <div aria-label={only ? t('apps.allowedList') : t('apps.offList')}>
        <div style={muted}>{only ? t('apps.onlyIn') : t('apps.staysOut')}</div>
        {value.apps.length === 0 ? (
          <div style={muted}>{only ? t('apps.noneYet') : t('apps.noneOff')}</div>
        ) : (
          <ul className="flex flex-wrap gap-1">
            {value.apps.map((name) => (
              <li key={name} className="flex items-center gap-1 rounded px-2 py-0.5" style={{ border: '1px solid var(--ph-color-border)' }}>
                {name}
                <button type="button" aria-label={t('apps.remove', { name })} onClick={() => remove(name)}>
                  ×
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      <form
        className="flex gap-1"
        onSubmit={(e) => {
          e.preventDefault();
          add(draft);
        }}
      >
        <input
          aria-label={only ? t('apps.addAllowed') : t('apps.addOff')}
          placeholder={t('apps.placeholder')}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          className="flex-1 rounded px-2 py-1"
        />
        <button type="submit" disabled={!appName(draft)}>
          {only ? t('apps.allow') : t('apps.turnOff')}
        </button>
      </form>

      {suggestions.length > 0 ? (
        <div className="flex flex-wrap items-center gap-1">
          <span style={muted}>{t('apps.openNow')}</span>
          {suggestions.map((name) => (
            <button key={name} type="button" onClick={() => add(name)} aria-label={only ? t('apps.allowName', { name }) : t('apps.turnOffName', { name })}>
              {name}
            </button>
          ))}
        </div>
      ) : null}

      <div style={muted}>
        {t('apps.alwaysOff', {
          list: alwaysOff.length ? ' (' + alwaysOff.slice(0, 4).join(', ') + '…)' : '',
        })}
      </div>

      {error ? (
        <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
          {error}
        </span>
      ) : null}
    </div>
  );
}
