// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Sound → Voice: realtime voice provider, its API key (kept in
 * Windows Credential Manager) and how many screen frames per second it gets.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';

export interface VoiceSettings {
  provider: string;
  max_fps: number;
  input_device: number | null;
  output_device: number | null;
  disclosure_version: number;
}

export const VOICE_PROVIDERS: { id: string; key: string; title: string; detail: string }[] = [
  {
    id: 'gemini_live',
    key: 'google',
    title: 'Gemini Live',
    detail: 'Google. Your voice and, while live screen is on, screen frames are sent to Google. Needs a Gemini API key.',
  },
  {
    id: 'openai_realtime',
    key: 'openai',
    title: 'OpenAI Realtime',
    detail: 'OpenAI. Your voice and, while live screen is on, screen frames are sent to OpenAI. Uses your OpenAI API key.',
  },
];

const DEFAULTS: VoiceSettings = {
  provider: 'gemini_live',
  max_fps: 1,
  input_device: null,
  output_device: null,
  disclosure_version: 0,
};

export function VoiceSection() {
  const [settings, setSettings] = useState<VoiceSettings>(DEFAULTS);
  const [hasKey, setHasKey] = useState(false);
  const [key, setKey] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const provider = VOICE_PROVIDERS.find((p) => p.id === settings.provider) ?? VOICE_PROVIDERS[0];

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<VoiceSettings>('get_voice_settings'))
      .then((s) => {
        if (live && s) setSettings({ ...DEFAULTS, ...s });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<boolean>('has_api_key', { provider: provider.key }))
      .then((h) => {
        if (live) setHasKey(Boolean(h));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [provider.key]);

  async function save(next: VoiceSettings) {
    try {
      const s = await invoke<VoiceSettings>('set_voice_settings', { settings: next });
      setSettings({ ...DEFAULTS, ...(s ?? next) });
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  async function saveKey() {
    try {
      await invoke('set_api_key', { provider: provider.key, key });
      setKey('');
      setHasKey(key.trim().length > 0);
      setSaved(true);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <Section heading="Voice">
      <div className="flex flex-col gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
        <div role="radiogroup" aria-label="Voice provider" className="flex flex-col gap-2">
          {VOICE_PROVIDERS.map((p) => (
            <label key={p.id} className="flex items-start gap-2">
              <input
                type="radio"
                name="voice-provider"
                checked={settings.provider === p.id}
                onChange={() => void save({ ...settings, provider: p.id })}
              />
              <span className="flex flex-col">
                <span className="font-medium">{p.title}</span>
                <span style={{ color: 'var(--ph-color-text-secondary)' }}>{p.detail}</span>
              </span>
            </label>
          ))}
        </div>
        <label className="flex items-center gap-2">
          <span>{provider.title} API key</span>
          <input
            type="password"
            autoComplete="off"
            aria-label={provider.title + ' API key'}
            value={key}
            placeholder={hasKey ? 'Saved in Credential Manager' : 'Paste key'}
            onChange={(e) => {
              setKey(e.target.value);
              setSaved(false);
            }}
            className="flex-1 min-w-0 px-2 py-1 rounded-md border border-surface-border bg-transparent"
          />
          <button type="button" className="px-2 py-1 rounded-md cursor-pointer bg-primary text-neutral" onClick={() => void saveKey()} disabled={!key.trim()}>
            Save
          </button>
        </label>
        {saved ? <span role="status">Key saved.</span> : null}
        <label className="flex items-center gap-2">
          <span>Screen frames per second</span>
          <input
            type="range"
            min={0.2}
            max={2}
            step={0.2}
            aria-label="Screen frames per second"
            value={settings.max_fps}
            onChange={(e) => void save({ ...settings, max_fps: Number(e.target.value) })}
          />
          <span>{settings.max_fps.toFixed(1)}</span>
        </label>
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          The provider never gets more than its own limit (Gemini Live: 1 per second). Frames are only sent while live screen is on. Audio and frames are never saved by PointHand.
        </span>
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
