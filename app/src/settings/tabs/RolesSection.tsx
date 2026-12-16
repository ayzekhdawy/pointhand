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

export interface RoleProvider {
  provider: string;
  model: string;
  base_url: string;
}

export interface RoleSettings {
  background: RoleProvider;
}

export const SAME: RoleProvider = { provider: '', model: '', base_url: '' };

export const ROLE_PROVIDER_CHOICES: { id: string; title: string }[] = [
  { id: '', title: 'Same as the Agent provider' },
  { id: 'ollama', title: 'Ollama (on this PC)' },
  { id: 'openai', title: 'OpenAI' },
  { id: 'anthropic', title: 'Anthropic' },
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
    <Section heading="Provider per role">
      <div className="flex flex-col gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          Typed requests use the provider above. The voice assistant is set in Settings → Sound → Voice.
        </span>
        <label className="flex items-center gap-2">
          <span>Background tasks</span>
          <select
            aria-label="Background task provider"
            value={bg.provider}
            onChange={(e) => {
              const provider = e.target.value;
              void save(provider ? { provider, model: SUGGESTED_MODEL[provider] ?? '', base_url: '' } : SAME);
            }}
            className="px-2 py-1 rounded-md border border-surface-border bg-transparent"
          >
            {ROLE_PROVIDER_CHOICES.map((c) => (
              <option key={c.id} value={c.id}>
                {c.title}
              </option>
            ))}
          </select>
        </label>
        {bg.provider ? (
          <>
            <label className="flex items-center gap-2">
              <span>Model</span>
              <input
                aria-label="Background task model"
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
                ? 'Runs on this PC; Ollama must be running with this model pulled.'
                : 'Uses the API key saved for this provider in Credential Manager.'}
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
