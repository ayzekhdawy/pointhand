// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Wizard step 2: choose how PointHand thinks (Local, Balanced or Fastest). */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { OllamaModels } from '../../../settings/tabs/OllamaModels';
import { type MessageKey, useI18n } from '../../../i18n';

export type ThinkChoice = 'local' | 'balanced' | 'fast';

export const THINK_CHOICES: { id: ThinkChoice; title: MessageKey; detail: MessageKey; provider: string; keyUrl: string }[] = [
  {
    id: 'local',
    title: 'think.local',
    detail: 'think.localDetail',
    provider: '',
    keyUrl: '',
  },
  {
    id: 'balanced',
    title: 'think.balanced',
    detail: 'think.balancedDetail',
    provider: 'google',
    keyUrl: 'https://aistudio.google.com/apikey',
  },
  {
    id: 'fast',
    title: 'think.fast',
    detail: 'think.fastDetail',
    provider: 'openai',
    keyUrl: 'https://platform.openai.com/api-keys',
  },
];

interface OllamaStatus {
  running: boolean;
  version?: string | null;
}

interface ModelAdvice {
  memory_gb?: number | null;
  recommended: string;
  larger?: string | null;
}

const muted = { color: 'var(--ph-color-text-secondary)' };

export function ThinkStep({
  choice,
  onChoice,
  keyDraft,
  onKeyDraft,
}: {
  choice: ThinkChoice;
  onChoice: (c: ThinkChoice) => void;
  keyDraft: string;
  onKeyDraft: (k: string) => void;
}) {
  const { t } = useI18n();
  const current = THINK_CHOICES.find((c) => c.id === choice) ?? THINK_CHOICES[1];
  const [hasKey, setHasKey] = useState(false);
  const [testing, setTesting] = useState(false);
  const [verdict, setVerdict] = useState<{ ok: boolean; text: string } | null>(null);
  const [ollama, setOllama] = useState<OllamaStatus | null>(null);
  const [advice, setAdvice] = useState<ModelAdvice | null>(null);

  useEffect(() => {
    if (!current.provider) return;
    let live = true;
    Promise.resolve()
      .then(() => invoke<boolean>('has_api_key', { provider: current.provider }))
      .then((v) => {
        if (live) setHasKey(Boolean(v));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [current.provider]);

  function checkOllama() {
    Promise.resolve()
      .then(() => Promise.all([invoke<OllamaStatus>('ollama_status'), invoke<ModelAdvice>('local_model_advice')]))
      .then(([s, a]) => {
        setOllama(s ?? { running: false });
        setAdvice(a ?? null);
      })
      .catch(() => setOllama({ running: false }));
  }

  useEffect(() => {
    if (choice === 'local') checkOllama();
  }, [choice]);

  async function test() {
    setTesting(true);
    setVerdict(null);
    try {
      const text = await invoke<string>('test_api_key', { provider: current.provider, key: keyDraft || null });
      setVerdict({ ok: true, text: text ?? t('think.keyWorks') });
    } catch (e) {
      setVerdict({ ok: false, text: String(e) });
    } finally {
      setTesting(false);
    }
  }

  const models = advice ? [advice.recommended, ...(advice.larger ? [advice.larger] : [])] : [];

  return (
    <div className="flex flex-col gap-3 text-xs">
      <div role="radiogroup" aria-label={t('think.aria')} className="flex flex-col gap-2">
        {THINK_CHOICES.map((c) => (
          <label
            key={c.id}
            className="flex items-start gap-2 rounded p-2 cursor-pointer"
            style={{ border: '1px solid ' + (c.id === choice ? 'var(--ph-color-accent)' : 'rgb(var(--ph-rgb-fg) / 0.1)') }}
          >
            <input type="radio" name="think" checked={c.id === choice} onChange={() => {
                setVerdict(null);
                onChoice(c.id);
              }} aria-label={t(c.title)} />
            <span className="flex flex-col">
              <strong>{t(c.title)}</strong>
              <span style={muted}>{t(c.detail)}</span>
            </span>
          </label>
        ))}
      </div>

      {current.provider ? (
        <div className="flex flex-col gap-1">
          <label className="flex flex-col gap-1">
            {t('voiceTab.apiKey', { provider: current.provider === 'google' ? 'Gemini' : 'OpenAI' })}
            <input
              type="password"
              autoComplete="off"
              aria-label={t('think.apiKey')}
              placeholder={hasKey ? t('think.keySaved') : t('think.pasteKey')}
              value={keyDraft}
              onChange={(e) => onKeyDraft(e.target.value)}
              className="rounded px-2 py-1"
            />
          </label>
          <div className="flex items-center gap-2">
            <button type="button" onClick={() => void invoke('open_url', { url: current.keyUrl })}>
              {t('think.getKey')}
            </button>
            <button type="button" disabled={testing || (!keyDraft && !hasKey)} onClick={() => void test()}>
              {testing ? t('think.testing') : t('think.test')}
            </button>
          </div>
          {verdict ? (
            <span role={verdict.ok ? 'status' : 'alert'} style={{ color: verdict.ok ? 'var(--ph-color-success, inherit)' : 'var(--ph-color-danger)' }}>
              {verdict.text}
            </span>
          ) : null}
          <span style={muted}>{t('think.keyNote')}</span>
        </div>
      ) : (
        <div className="flex flex-col gap-1">
          {ollama === null ? (
            <span style={muted}>{t('think.looking')}</span>
          ) : ollama.running ? (
            <>
              <span role="status">
                {ollama.version ? t('think.runningVersion', { version: ollama.version }) : t('think.running')}
              </span>
              {advice?.memory_gb ? (
                <span style={muted}>
                  {advice.larger
                    ? t('think.adviceLarger', { gb: advice.memory_gb, model: advice.recommended, larger: advice.larger })
                    : t('think.advice', { gb: advice.memory_gb, model: advice.recommended })}
                </span>
              ) : null}
              {models.length ? <OllamaModels names={models} /> : null}
            </>
          ) : (
            <>
              <span>{t('think.notRunning')}</span>
              <div className="flex gap-2">
                <button type="button" onClick={() => void invoke('open_url', { url: 'https://ollama.com/download' })}>
                  {t('think.install')}
                </button>
                <button type="button" onClick={checkOllama}>
                  {t('think.checkAgain')}
                </button>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
