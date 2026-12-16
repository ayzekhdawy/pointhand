// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Agent → Profile: one choice that sets the voice provider, the
 * provider for background tasks, the model speed and (for Local) the Agent
 * provider together. Picking a profile first lists exactly what changes;
 * nothing is saved until Apply. Any other mix shows as Custom. Keys stay in
 * Credential Manager; a profile never touches them.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';
import type { RawAppConfig } from '../types';
import { OllamaModels } from './OllamaModels';
import { SAME, toRoles, type RoleProvider, type RoleSettings } from './RolesSection';

export type ProfileId = 'fast' | 'balanced' | 'local' | 'custom';

export const OLLAMA_URL = 'http://127.0.0.1:11434';

export const PROFILES: { id: ProfileId; title: string; detail: string }[] = [
  {
    id: 'fast',
    title: 'Fast',
    detail: 'Cloud voice with OpenAI Realtime (quickest replies), smaller screenshots, less thinking per step.',
  },
  {
    id: 'balanced',
    title: 'Balanced',
    detail: 'Cloud voice with Gemini Live, full-size screenshots. Best accuracy for most tasks.',
  },
  {
    id: 'local',
    title: 'Local',
    detail: 'Everything on this PC: Whisper, Ollama and Piper. Needs no key and no internet after the downloads.',
  },
  { id: 'custom', title: 'Custom', detail: 'Your own mix. Change each setting where it lives.' },
];

/** The settings a profile looks at. */
export interface ProfileState {
  agentProvider: string;
  speed: string;
  voiceProvider: string;
  maxFps: number;
  background: RoleProvider;
  ollamaModel: string;
}

export interface VoiceSettingsLike {
  provider?: string;
  max_fps?: number;
  local?: { ollama_model?: string };
  [key: string]: unknown;
}

const CLOUD: Record<'fast' | 'balanced', { voice: string; voiceTitle: string; speed: string; fps: number }> = {
  fast: { voice: 'openai_realtime', voiceTitle: 'OpenAI Realtime (uses your OpenAI key)', speed: 'fast', fps: 1 },
  balanced: { voice: 'gemini_live', voiceTitle: 'Gemini Live (needs a Google key)', speed: 'balanced', fps: 1 },
};

export function detectProfile(s: ProfileState): ProfileId {
  if (s.voiceProvider === 'local') {
    return s.agentProvider === 'ollama' && s.background.provider === 'ollama' ? 'local' : 'custom';
  }
  if (s.background.provider !== '') return 'custom';
  for (const id of ['fast', 'balanced'] as const) {
    if (s.voiceProvider === CLOUD[id].voice && s.speed === CLOUD[id].speed && Math.abs(s.maxFps - CLOUD[id].fps) < 0.01) return id;
  }
  return 'custom';
}

/** What applying a profile would change, in words; empty when nothing. */
export function profileChanges(id: ProfileId, s: ProfileState): string[] {
  const out: string[] = [];
  if (id === 'custom') return out;
  if (id === 'local') {
    if (s.voiceProvider !== 'local') out.push('Voice assistant: Local (on this PC)');
    if (s.agentProvider !== 'ollama') out.push('Agent provider: Ollama with ' + s.ollamaModel);
    if (s.background.provider !== 'ollama') out.push('Background tasks: Ollama with ' + s.ollamaModel);
    return out;
  }
  const c = CLOUD[id];
  if (s.voiceProvider !== c.voice) out.push('Voice assistant: ' + c.voiceTitle);
  if (Math.abs(s.maxFps - c.fps) >= 0.01) out.push('Screen frames for voice: ' + c.fps + ' a second');
  if (s.speed !== c.speed) out.push('Model speed: ' + (c.speed === 'fast' ? 'Fast' : 'Balanced'));
  if (s.background.provider !== '') out.push('Background tasks: same as the Agent provider');
  if (s.agentProvider === 'ollama') {
    out.push('The Agent provider stays Ollama; choose a cloud one under Provider if you want typed requests in the cloud too');
  }
  return out;
}

function speedOf(config: RawAppConfig): string {
  const v = (config.agent as { speed?: unknown }).speed;
  return typeof v === 'string' && v ? v : 'balanced';
}

export interface ProfileApplied {
  voice: VoiceSettingsLike;
  roles: RoleSettings;
  /** The new app config when an agent field changed. */
  config: RawAppConfig | null;
}

function setAgentField(key: string, value: unknown): Promise<RawAppConfig> {
  return invoke<RawAppConfig>('set_config_field', { section: 'agent', key, value });
}

/** Applies a profile; shared by Settings and the first-run wizard. */
export async function applyProfile(id: 'fast' | 'balanced' | 'local', voice: VoiceSettingsLike, state: ProfileState): Promise<ProfileApplied> {
  let config: RawAppConfig | null = null;
  if (id === 'local') {
    const model = state.ollamaModel;
    const savedVoice = await invoke<VoiceSettingsLike>('set_voice_settings', { settings: { ...voice, provider: 'local' } });
    const roles = await invoke<RoleSettings>('set_role_providers', {
      settings: { background: { provider: 'ollama', model, base_url: OLLAMA_URL } },
    });
    if (state.agentProvider !== 'ollama') {
      await setAgentField('provider', 'ollama');
      await setAgentField('model', model);
      config = await setAgentField('base_url', OLLAMA_URL);
    }
    return { voice: savedVoice ?? { ...voice, provider: 'local' }, roles, config };
  }
  const c = CLOUD[id];
  const savedVoice = await invoke<VoiceSettingsLike>('set_voice_settings', {
    settings: { ...voice, provider: c.voice, max_fps: c.fps },
  });
  const roles = await invoke<RoleSettings>('set_role_providers', { settings: { background: SAME } });
  if (state.speed !== c.speed) config = await setAgentField('speed', c.speed);
  return { voice: savedVoice ?? { ...voice, provider: c.voice, max_fps: c.fps }, roles, config };
}

export function ProfilesSection({
  config,
  onSaved,
}: {
  config: RawAppConfig;
  onSaved: (next: RawAppConfig) => void;
}) {
  const [voice, setVoice] = useState<VoiceSettingsLike | null>(null);
  const [roles, setRoles] = useState<RoleSettings>({ background: SAME });
  const [pending, setPending] = useState<ProfileId | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => Promise.all([invoke<VoiceSettingsLike>('get_voice_settings'), invoke<RoleSettings>('get_role_providers')]))
      .then(([v, r]) => {
        if (!live) return;
        setVoice(v ?? {});
        setRoles(toRoles(r));
      })
      .catch(() => {
        if (live) setVoice({});
      });
    return () => {
      live = false;
    };
  }, []);

  const state: ProfileState = {
    agentProvider: config.agent.provider,
    speed: speedOf(config),
    voiceProvider: typeof voice?.provider === 'string' ? voice.provider : 'gemini_live',
    maxFps: typeof voice?.max_fps === 'number' ? voice.max_fps : 1,
    background: roles.background,
    ollamaModel: voice?.local?.ollama_model || 'qwen2.5:3b',
  };
  const current = detectProfile(state);
  const shown = pending ?? current;
  const changes = pending ? profileChanges(pending, state) : [];

  async function apply(id: ProfileId) {
    if (id === 'custom' || !voice) return;
    setBusy(true);
    setError(null);
    try {
      const r = await applyProfile(id, voice, state);
      setVoice(r.voice);
      setRoles(toRoles(r.roles));
      const next = r.config;
      if (next) onSaved(next);
      setPending(null);
      setDone(PROFILES.find((p) => p.id === id)?.title + ' profile applied.');
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Section heading="Profile">
      <div role="radiogroup" aria-label="Profile" className="flex flex-col gap-1">
        {PROFILES.map((p) => (
          <label key={p.id} className="flex items-start gap-2 text-xs cursor-pointer">
            <input
              type="radio"
              name="profile"
              value={p.id}
              checked={shown === p.id}
              disabled={busy || voice === null}
              onChange={() => {
                setDone(null);
                setPending(p.id === current ? null : p.id);
              }}
              aria-label={p.title}
            />
            <span>
              <span className="font-medium">{p.title}</span>
              {p.id === current ? <span> (current)</span> : null}{' '}
              <span style={{ color: 'var(--ph-color-text-secondary)' }}>{p.detail}</span>
            </span>
          </label>
        ))}
      </div>
      {pending === 'custom' ? (
        <p className="text-xs" role="note">
          Custom keeps your settings as they are. Change the voice in Settings → Sound → Voice and the providers below.
        </p>
      ) : null}
      {pending && pending !== 'custom' ? (
        <div className="flex flex-col gap-1 text-xs" aria-label="Profile changes">
          {changes.length ? (
            <>
              <span>This changes:</span>
              <ul className="list-disc pl-4">
                {changes.map((c) => (
                  <li key={c}>{c}</li>
                ))}
              </ul>
            </>
          ) : (
            <span>Nothing to change.</span>
          )}
          {pending === 'local' ? (
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              The Local profile needs Ollama running and the voice downloads in Settings → Sound → Voice.
            </span>
          ) : null}
          {pending === 'local' ? <OllamaModels names={[state.ollamaModel]} /> : null}
          <div className="flex gap-2">
            <button
              type="button"
              className="px-2 py-1 rounded-md cursor-pointer bg-primary text-neutral"
              disabled={busy}
              onClick={() => void apply(pending)}
            >
              {busy ? 'Applying…' : 'Apply'}
            </button>
            <button type="button" className="px-2 py-1 rounded-md cursor-pointer" disabled={busy} onClick={() => setPending(null)}>
              Cancel
            </button>
          </div>
        </div>
      ) : null}
      {done ? (
        <span role="status" className="text-xs">
          {done}
        </span>
      ) : null}
      {error ? (
        <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>
          {error}
        </span>
      ) : null}
    </Section>
  );
}
