// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * The first-run wizard: Welcome → how it thinks → microphone → allowed
 * apps → connect and try it. Every step after Welcome can be skipped and
 * changed later in Settings.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { IntroStep } from '../IntroStep';
import { ThinkStep, THINK_CHOICES, type ThinkChoice } from './ThinkStep';
import { MicStep } from './MicStep';
import { ConnectStep } from './ConnectStep';
import { AllowedAppsEditor } from '../../../settings/components/AllowedAppsEditor';
import { applyProfile, type VoiceSettingsLike } from '../../../settings/tabs/ProfilesSection';
import { SAME } from '../../../settings/tabs/RolesSection';
import type { RawAppConfig } from '../../../settings/types';
import { type MessageKey, useI18n } from '../../../i18n';

export const STEP_TITLES: MessageKey[] = [
  'wizard.step.welcome',
  'wizard.step.think',
  'wizard.step.mic',
  'wizard.step.apps',
  'wizard.step.connect',
];

const card = {
  width: 420,
  maxHeight: 600,
  display: 'flex',
  flexDirection: 'column' as const,
  background: 'rgb(var(--ph-rgb-surface-raised) / 0.97)',
  border: '1px solid rgb(var(--ph-rgb-fg) / 0.08)',
  borderRadius: 8,
  padding: '20px 22px',
  color: 'var(--ph-color-text)',
  fontFamily: "Inter, 'Segoe UI Variable', 'Segoe UI', system-ui, sans-serif",
};

export function FirstRunWizard({ onComplete }: { onComplete: () => void }) {
  const { t } = useI18n();
  const [step, setStep] = useState(0);
  const [choice, setChoice] = useState<ThinkChoice>('balanced');
  const [keyDraft, setKeyDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [config, setConfig] = useState<RawAppConfig | null>(null);
  const [voice, setVoice] = useState<VoiceSettingsLike>({});

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => Promise.all([invoke<RawAppConfig>('get_config'), invoke<VoiceSettingsLike>('get_voice_settings')]))
      .then(([c, v]) => {
        if (!live) return;
        setConfig(c ?? null);
        setVoice(v ?? {});
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  /** Saves the key (if one was typed) and applies the chosen profile. */
  async function saveThinking() {
    const provider = THINK_CHOICES.find((c) => c.id === choice)?.provider ?? '';
    if (provider && keyDraft.trim()) {
      await invoke('set_api_key', { provider, key: keyDraft.trim() });
      setKeyDraft('');
    }
    const agent = (config?.agent ?? {}) as { provider?: string; speed?: string };
    await applyProfile(choice, voice, {
      agentProvider: agent.provider ?? 'openai',
      speed: agent.speed || 'balanced',
      voiceProvider: typeof voice.provider === 'string' ? voice.provider : 'gemini_live',
      maxFps: typeof voice.max_fps === 'number' ? voice.max_fps : 1,
      background: SAME,
      ollamaModel: voice.local?.ollama_model || 'qwen2.5:3b',
    });
  }

  async function next() {
    setError(null);
    if (step === 1) {
      setBusy(true);
      try {
        await saveThinking();
      } catch (e) {
        setError(String(e));
        return;
      } finally {
        setBusy(false);
      }
    }
    setStep((s) => Math.min(s + 1, STEP_TITLES.length - 1));
  }

  async function finish() {
    setBusy(true);
    try {
      await invoke('finish_onboarding');
      onComplete();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  if (step === 0) {
    return <IntroStep onComplete={onComplete} onNext={() => setStep(1)} />;
  }

  const last = step === STEP_TITLES.length - 1;

  return (
    <div style={{ minHeight: '100vh', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
      <div style={card} role="dialog" aria-label={t('wizard.aria')}>
        <div className="flex items-center justify-between text-xs" style={{ marginBottom: 10 }}>
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>
            {t('wizard.stepOf', { n: step + 1, total: STEP_TITLES.length })}
          </span>
          <div className="flex gap-1" aria-hidden="true">
            {STEP_TITLES.map((title, i) => (
              <span
                key={title}
                style={{
                  width: 6,
                  height: 6,
                  borderRadius: 3,
                  background: i <= step ? 'var(--ph-color-accent)' : 'rgb(var(--ph-rgb-fg) / 0.15)',
                }}
              />
            ))}
          </div>
        </div>
        <h1 style={{ fontSize: 18, fontWeight: 700, margin: '0 0 12px' }}>{t(STEP_TITLES[step])}</h1>
        <div style={{ overflowY: 'auto', flex: 1 }}>
          {step === 1 ? <ThinkStep choice={choice} onChoice={setChoice} keyDraft={keyDraft} onKeyDraft={setKeyDraft} /> : null}
          {step === 2 ? <MicStep /> : null}
          {step === 3 ? (
            <div className="flex flex-col gap-2 text-xs">
              <span>{t('wizard.appsIntro')}</span>
              <AllowedAppsEditor />
            </div>
          ) : null}
          {step === 4 ? <ConnectStep /> : null}
        </div>
        {error ? (
          <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)', marginTop: 8 }}>
            {error}
          </span>
        ) : null}
        <div className="flex items-center justify-between" style={{ marginTop: 14 }}>
          <button type="button" onClick={() => setStep((s) => s - 1)} disabled={busy}>
            {t('wizard.back')}
          </button>
          <div className="flex gap-2">
            {!last ? (
              <button type="button" onClick={() => setStep((s) => s + 1)} disabled={busy}>
                {t('wizard.skip')}
              </button>
            ) : null}
            {last ? (
              <button type="button" onClick={() => void finish()} disabled={busy}>
                {t('wizard.finish')}
              </button>
            ) : (
              <button type="button" onClick={() => void next()} disabled={busy}>
                {busy ? t('wizard.saving') : t('wizard.next')}
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
