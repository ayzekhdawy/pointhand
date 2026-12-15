// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Agent tab - provider, model, base URL, and API key for agent mode.
 */

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section, TextField, Dropdown, Toggle } from '../components';
import { SaveField } from '../components/SaveField';
import { configHelp } from '../configHelpers';
import type { RawAppConfig } from '../types';

type AgentProvider = 'ollama' | 'openai' | 'anthropic';

const PROVIDERS: AgentProvider[] = ['ollama', 'openai', 'anthropic'];
const PROVIDER_LABELS: Record<AgentProvider, string> = {
  ollama: 'Ollama (Local)',
  openai: 'OpenAI',
  anthropic: 'Anthropic',
};

interface AgentTabProps {
  config: RawAppConfig;
  resyncToken: number;
  onSaved: (next: RawAppConfig) => void;
}

export function AgentTab({ config, resyncToken, onSaved }: AgentTabProps) {
  const [apiKey, setApiKey] = useState('');
  const provider = config.agent.provider as AgentProvider;

  const [hasKey, setHasKey] = useState(false);
  const [maxWorkers, setMaxWorkers] = useState('2');
  const [autoResume, setAutoResume] = useState(true);

  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const s = await invoke<Record<string, string>>('get_settings');
        if (alive && s && s['agent_max_workers']) setMaxWorkers(s['agent_max_workers']);
        if (alive && s && s['agent_auto_resume'] === 'false') setAutoResume(false);
      } catch {
        // defaults
      }
    })();
    return () => { alive = false; };
  }, []);

  async function saveMaxWorkers(value: string) {
    setMaxWorkers(value);
    try {
      await invoke('set_setting', { key: 'agent_max_workers', value });
    } catch {
      // ignore
    }
  }

  async function saveAutoResume(next: boolean) {
    setAutoResume(next);
    try {
      await invoke('set_setting', { key: 'agent_auto_resume', value: next ? 'true' : 'false' });
      await invoke('set_auto_resume', { enabled: next });
    } catch {
      // ignore
    }
  }

  // Keys live in Windows Credential Manager; the UI only learns whether one is saved.
  useEffect(() => {
    if (provider === 'ollama') return;
    let alive = true;
    void (async () => {
      try {
        const has = await invoke<boolean>('has_api_key', { provider });
        if (alive) setHasKey(Boolean(has));
      } catch {
        if (alive) setHasKey(false);
      }
    })();
    return () => { alive = false; };
  }, [provider]);

  async function saveApiKey(key: string) {
    if (provider === 'ollama' || !key.trim()) return;
    try {
      await invoke('set_api_key', { provider, key });
      setHasKey(true);
      setApiKey('');
    } catch {
      // keep the typed key so the user can retry
    }
  }

  async function clearApiKey() {
    try {
      await invoke('clear_api_key', { provider });
      setHasKey(false);
    } catch {
      // ignore
    }
  }

  return (
    <>
      <Section heading="Provider">
        <SaveField
          section="agent"
          fieldKey="provider"
          label="Provider"
          helper={configHelp('agent', 'provider')}
          initialValue={config.agent.provider}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <Dropdown
              value={value as AgentProvider}
              options={PROVIDERS}
              onChange={(next) => setValue(next)}
              ariaLabel="Agent provider"
            />
          )}
        />
      </Section>

      <Section heading="Model">
        <SaveField
          section="agent"
          fieldKey="model"
          label="Agent model"
          helper={configHelp('agent', 'model')}
          initialValue={config.agent.model}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue, errored) => (
            <TextField
              value={value}
              onChange={setValue}
              placeholder="e.g. llama3.2, gpt-4o, claude-sonnet-4-20250514"
              errored={errored}
              ariaLabel="Agent model"
            />
          )}
        />
      </Section>

      <Section heading="Connection">
        <SaveField
          section="agent"
          fieldKey="base_url"
          label="Base URL"
          helper={configHelp('agent', 'base_url')}
          initialValue={config.agent.base_url}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue, errored) => (
            <TextField
              value={value}
              onChange={setValue}
              placeholder={
                provider === 'openai'
                  ? 'https://api.openai.com/v1'
                  : provider === 'anthropic'
                    ? 'https://api.anthropic.com'
                    : 'http://127.0.0.1:11434'
              }
              errored={errored}
              ariaLabel="Agent base URL"
            />
          )}
        />
      </Section>

      <Section heading="Tasks">
        <div className="flex flex-col gap-2">
          <label htmlFor="agent-max-workers" className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
            Tasks that can run at once
          </label>
          <select
            id="agent-max-workers"
            value={maxWorkers}
            onChange={(e) => void saveMaxWorkers(e.target.value)}
            className="bg-transparent text-sm"
            style={{ color: 'var(--ph-color-text)' }}
          >
            {['1', '2', '3', '4'].map((n) => (
              <option key={n} value={n}>{n}</option>
            ))}
          </select>
          <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
            Only one task uses the mouse and keyboard at a time; the others wait or work in the background. Applies after restart.
          </span>
          <div className="flex items-center justify-between gap-3 mt-2">
            <span id="agent-auto-resume-label" className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
              Continue by itself when I stop using the mouse
            </span>
            <Toggle
              checked={autoResume}
              onChange={(next) => void saveAutoResume(next)}
              ariaLabel="Continue by itself when I stop using the mouse"
            />
          </div>
          <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
            Touching the mouse or keyboard always pauses the agent. When this is on, it carries on 1.5 seconds after you stop; when off, press Resume. Press Escape twice to stop everything.
          </span>
        </div>
      </Section>

      {provider !== 'ollama' ? (
        <Section heading="API Key">
          <div className="flex flex-col gap-2">
            <label className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
              API Key ({PROVIDER_LABELS[provider]})
            </label>
            <input
              type="password"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
              onBlur={() => saveApiKey(apiKey)}
              placeholder={hasKey ? 'Saved. Type a new key to replace it.' : provider === 'openai' ? 'sk-...' : 'sk-ant-...'}
              className="w-full bg-transparent border-b border-white/20 text-sm focus:outline-none focus:border-primary"
              style={{ color: 'var(--ph-color-text)', padding: '4px 0' }}
            />
            <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
              Stored in Windows Credential Manager, never in config.toml or the app database.
            </span>
            {hasKey ? (
              <button
                type="button"
                onClick={() => void clearApiKey()}
                className="self-start text-xs underline"
                style={{ color: 'var(--ph-color-text-secondary)' }}
              >
                Remove saved key
              </button>
            ) : null}
          </div>
        </Section>
      ) : null}
    </>
  );
}