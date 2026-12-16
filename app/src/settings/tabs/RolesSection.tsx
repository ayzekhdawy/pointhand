// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Agent → Provider per role. Typed requests use the provider
 * above; background tasks (the Tasks panel and tasks the voice assistant
 * starts) can use another one. The voice assistant is set in Settings →
 * Sound → Voice. Keys come from Credential Manager, saved per provider.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';
import { type MessageKey, useI18n } from '../../i18n';

export interface RoleProvider {
  provider: string;
  model: string;
  base_url: string;
}

export interface RoleSettings {
  background: RoleProvider;
}

export const SAME: RoleProvider = { provider: '', model: '', base_url: '' };

export const ROLE_PROVIDER_CHOICES: { id: string; title: MessageKey }[] = [
  { id: '', title: 'roles.same' },
  { id: 'ollama', title: 'roles.ollama' },
  { id: 'openai', title: 'roles.openai' },
  { id: 'anthropic', title: 'roles.anthropic' },
];

const SUGGESTED_MODEL: Record<string, string> = {
  ollama: 'qwen2.5:3b',
  openai: 'gpt-4.1-mini',
  anthropic: 'claude-sonnet-4-5',
};

export function toRoles(v: unknown): RoleSettings {
  const b = (v as { background?: Partial<RoleProvider> } | null)?.background;
  return {
    background: {
      provider: typeof b?.provider === 'string' ? b.provider : '',
      model: typeof b?.model === 'string' ? b.model : '',
      base_url: typeof b?.base_url === 'string' ? b.base_url : '',
    },
  };
}

export function RolesSection() {
  const { t } = useI18n();
  const [roles, setRoles] = useState<RoleSettings>({ background: SAME });
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<RoleSettings>('get_role_providers'))
      .then((r) => {
        if (live && r) setRoles(toRoles(r));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  async function save(background: RoleProvider) {
    try {
      const saved = await invoke<RoleSettings>('set_role_providers', { settings: { background } });
      setRoles(toRoles(saved ?? { background }));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  const bg = roles.background;
  return (
    <Section heading={t('roles.heading')}>
      <div className="flex flex-col gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          {t('roles.intro')}
        </span>
        <label className="flex items-center gap-2">
          <span>{t('roles.background')}</span>
          <select
            aria-label={t('roles.backgroundProvider')}
            value={bg.provider}
            onChange={(e) => {
              const provider = e.target.value;
              void save(provider ? { provider, model: SUGGESTED_MODEL[provider] ?? '', base_url: '' } : SAME);
            }}
            className="px-2 py-1 rounded-md border border-surface-border bg-transparent"
          >
            {ROLE_PROVIDER_CHOICES.map((c) => (
              <option key={c.id} value={c.id}>
                {t(c.title)}
              </option>
            ))}
          </select>
        </label>
        {bg.provider ? (
          <>
            <label className="flex items-center gap-2">
              <span>{t('roles.model')}</span>
              <input
                aria-label={t('roles.backgroundModel')}
                key={'m-' + bg.model}
                defaultValue={bg.model}
                onBlur={(e) => {
                  const model = e.target.value.trim();
                  if (model && model !== bg.model) void save({ ...bg, model });
                }}
                className="flex-1 min-w-0 px-2 py-1 rounded-md border border-surface-border bg-transparent"
              />
            </label>
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              {bg.provider === 'ollama'
                ? t('roles.ollamaHelp')
                : t('roles.keyHelp')}
            </span>
          </>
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
