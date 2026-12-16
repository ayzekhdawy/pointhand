// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Agent tab - provider, model, base URL, and API key for agent mode.
 */

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { AutonomySection } from './AutonomySection';
import { RolesSection } from './RolesSection';
import { BehaviorSection } from './BehaviorSection';
import { ProfilesSection } from './ProfilesSection';
import { HotkeysSection } from './HotkeysSection';
import { AllowedAppsSection } from './AllowedAppsSection';

import { Section, TextField, Dropdown, Toggle } from '../components';
import { SaveField } from '../components/SaveField';
import { configHelp } from '../configHelpers';
import type { RawAppConfig } from '../types';
import { currentT, type Translate } from '../translate';
import { useI18n } from '../../i18n';

type AgentProvider = 'ollama' | 'openai' | 'anthropic';

const PROVIDERS: AgentProvider[] = ['ollama', 'openai', 'anthropic'];
const PROVIDER_LABELS: Record<AgentProvider, string> = {
  ollama: 'Ollama (Local)',
  openai: 'OpenAI',
  anthropic: 'Anthropic',
};

/** Live-stream metrics from the backend (last minute). */
export interface StreamMetrics {
  frames_per_min: number;
  bytes_per_min: number;
  median_latency_ms: number;
  last_encode_ms: number;
}

interface StreamStatus {
  settings?: { enabled: boolean };
  running: boolean;
  metrics: StreamMetrics | null;
}

export const STREAM_SIZES = ['768', '1024', '1280', '1600'];

/** "12 frames · 340 KB in the last minute · median 85 ms (encode 20 ms)". */
export function formatStreamMetrics(m: StreamMetrics | null, t: Translate = currentT): string {
  if (!m) return t('agent.stream.notRunning');
  const kb = Math.round(m.bytes_per_min / 1024);
  return t('agent.stream.metrics', {
    frames: m.frames_per_min,
    kb,
    median: m.median_latency_ms,
    encode: m.last_encode_ms,
  });
}

interface AgentTabProps {
  config: RawAppConfig;
  resyncToken: number;
  onSaved: (next: RawAppConfig) => void;
}

export function AgentTab({ config, resyncToken, onSaved }: AgentTabProps) {
  const { t } = useI18n();
  const [apiKey, setApiKey] = useState('');
  const provider = config.agent.provider as AgentProvider;

  const [hasKey, setHasKey] = useState(false);
  const [maxWorkers, setMaxWorkers] = useState('2');
  const [autoResume, setAutoResume] = useState(true);
  const [liveStream, setLiveStream] = useState(false);
  const [streamSize, setStreamSize] = useState('1280');
  const [streamDebug, setStreamDebug] = useState(false);
  const [streamMetrics, setStreamMetrics] = useState<StreamMetrics | null>(null);

  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const s = await invoke<Record<string, string>>('get_settings');
        if (alive && s && s['agent_max_workers']) setMaxWorkers(s['agent_max_workers']);
        if (alive && s && s['agent_auto_resume'] === 'false') setAutoResume(false);
        if (alive && s && s['live_stream'] === 'true') setLiveStream(true);
        if (alive && s && s['live_stream'] === undefined) {
          // Never chosen: show what applies (Developer mode may turn it on).
          const st = await invoke<StreamStatus>('get_live_stream').catch(() => null);
          if (alive && st?.settings?.enabled) setLiveStream(true);
        }
        if (alive && s && STREAM_SIZES.includes(s['live_stream_long_edge'])) setStreamSize(s['live_stream_long_edge']);
        if (alive && s && s['live_stream_debug'] === 'true') setStreamDebug(true);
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

  // Metrics while the live screen is on (every 2 s while this tab is open).
  useEffect(() => {
    if (!liveStream) return;
    let alive = true;
    const poll = async () => {
      try {
        const st = await invoke<StreamStatus>('get_live_stream');
        if (alive) setStreamMetrics(st?.metrics ?? null);
      } catch {
        // not available
      }
    };
    void poll();
    const id = setInterval(() => void poll(), 2000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [liveStream]);

  async function saveStream(next: { enabled?: boolean; size?: string; debug?: boolean }) {
    const enabled = next.enabled ?? liveStream;
    const size = next.size ?? streamSize;
    const debug = next.debug ?? streamDebug;
    setLiveStream(enabled);
    if (!enabled) setStreamMetrics(null);
    setStreamSize(size);
    setStreamDebug(debug);
    try {
      await invoke('set_setting', { key: 'live_stream', value: enabled ? 'true' : 'false' });
      await invoke('set_setting', { key: 'live_stream_long_edge', value: size });
      await invoke('set_setting', { key: 'live_stream_debug', value: debug ? 'true' : 'false' });
      await invoke('set_live_stream', { settings: { enabled, long_edge: Number(size), debug_recording: debug } });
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
      <ProfilesSection config={config} onSaved={onSaved} />
      <AutonomySection />
      <AllowedAppsSection />
      <HotkeysSection />
      <Section heading={t('agent.provider')}>
        <SaveField
          section="agent"
          fieldKey="provider"
          label={t('agent.provider')}
          helper={t(configHelp('agent', 'provider'))}
          initialValue={config.agent.provider}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <Dropdown
              value={value as AgentProvider}
              options={PROVIDERS}
              onChange={(next) => setValue(next)}
              ariaLabel={t('agent.providerAria')}
            />
          )}
        />
      </Section>

      <Section heading={t('agent.modelHeading')}>
        <SaveField
          section="agent"
          fieldKey="model"
          label={t('agent.model')}
          helper={t(configHelp('agent', 'model'))}
          initialValue={config.agent.model}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue, errored) => (
            <TextField
              value={value}
              onChange={setValue}
              placeholder={t('agent.modelPlaceholder')}
              errored={errored}
              ariaLabel={t('agent.model')}
            />
          )}
        />
      </Section>

      <Section heading={t('agent.connection')}>
        <SaveField
          section="agent"
          fieldKey="base_url"
          label={t('agent.baseUrl')}
          helper={t(configHelp('agent', 'base_url'))}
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
              ariaLabel={t('agent.baseUrlAria')}
            />
          )}
        />
      </Section>

      <RolesSection />
      <BehaviorSection config={config} resyncToken={resyncToken} onSaved={onSaved} />

      <Section heading={t('agent.tasks')}>
        <div className="flex flex-col gap-2">
          <label htmlFor="agent-max-workers" className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
            {t('agent.maxWorkers')}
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
            {t('agent.maxWorkersHelp')}
          </span>
          <div className="flex items-center justify-between gap-3 mt-2">
            <span id="agent-auto-resume-label" className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('agent.autoResume')}
            </span>
            <Toggle
              checked={autoResume}
              onChange={(next) => void saveAutoResume(next)}
              ariaLabel={t('agent.autoResume')}
            />
          </div>
          <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
            {t('agent.autoResumeHelp')}
          </span>
        </div>
      </Section>

      <Section heading={t('agent.live')}>
        <div className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-3">
            <span className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('agent.liveToggle')}
            </span>
            <Toggle
              checked={liveStream}
              onChange={(next) => void saveStream({ enabled: next })}
              ariaLabel={t('agent.liveToggle')}
            />
          </div>
          <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
            {t('agent.liveHelp')}
          </span>
          <label htmlFor="live-stream-size" className="text-xs font-medium mt-1" style={{ color: 'var(--ph-color-text-secondary)' }}>
            {t('agent.frameSize')}
          </label>
          <select
            id="live-stream-size"
            value={streamSize}
            onChange={(e) => void saveStream({ size: e.target.value })}
            className="bg-transparent text-sm"
            style={{ color: 'var(--ph-color-text)' }}
          >
            {STREAM_SIZES.map((n) => (
              <option key={n} value={n}>{n} px</option>
            ))}
          </select>
          <div className="flex items-center justify-between gap-3 mt-2">
            <span className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('agent.debugRec')}
            </span>
            <Toggle
              checked={streamDebug}
              onChange={(next) => void saveStream({ debug: next })}
              ariaLabel={t('agent.debugRec')}
            />
          </div>
          <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
            {t('agent.debugRecHelp')}
          </span>
          {liveStream ? (
            <span role="status" className="text-xs mt-1" style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('agent.performance', { metrics: formatStreamMetrics(streamMetrics, t) })}
            </span>
          ) : null}
        </div>
      </Section>

      {provider !== 'ollama' ? (
        <Section heading={t('agent.apiKey')}>
          <div className="flex flex-col gap-2">
            <label className="text-xs font-medium" style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('agent.apiKeyFor', { provider: PROVIDER_LABELS[provider] })}
            </label>
            <input
              type="password"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
              onBlur={() => saveApiKey(apiKey)}
              placeholder={hasKey ? t('agent.keySaved') : provider === 'openai' ? 'sk-...' : 'sk-ant-...'}
              className="w-full bg-transparent border-b border-white/20 text-sm focus:outline-none focus:border-primary"
              style={{ color: 'var(--ph-color-text)', padding: '4px 0' }}
            />
            <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('agent.keyStored')}
            </span>
            {hasKey ? (
              <button
                type="button"
                onClick={() => void clearApiKey()}
                className="self-start text-xs underline"
                style={{ color: 'var(--ph-color-text-secondary)' }}
              >
                {t('agent.keyRemove')}
              </button>
            ) : null}
          </div>
        </Section>
      ) : null}
    </>
  );
}