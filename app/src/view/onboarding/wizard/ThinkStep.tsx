// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** Wizard step 2: choose how PointHand thinks (Local, Balanced or Fastest). */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { OllamaModels } from '../../../settings/tabs/OllamaModels';

export type ThinkChoice = 'local' | 'balanced' | 'fast';

export const THINK_CHOICES: { id: ThinkChoice; title: string; detail: string; provider: string; keyUrl: string }[] = [
  {
    id: 'local',
    title: 'Local',
    detail: 'Private and free. Everything runs on this PC with Ollama. Slower than the cloud.',
    provider: '',
    keyUrl: '',
  },
  {
    id: 'balanced',
    title: 'Balanced (recommended)',
    detail: 'Gemini Live from Google. Accurate and quick. Needs a free Gemini API key.',
    provider: 'google',
    keyUrl: 'https://aistudio.google.com/apikey',
  },
  {
    id: 'fast',
    title: 'Fastest',
    detail: 'OpenAI Realtime. The quickest replies. Needs an OpenAI API key (paid).',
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
      setVerdict({ ok: true, text: text ?? 'The key works.' });
    } catch (e) {
      setVerdict({ ok: false, text: String(e) });
    } finally {
      setTesting(false);
    }
  }

  const models = advice ? [advice.recommended, ...(advice.larger ? [advice.larger] : [])] : [];

  return (
    <div className="flex flex-col gap-3 text-xs">
      <div role="radiogroup" aria-label="How PointHand thinks" className="flex flex-col gap-2">
        {THINK_CHOICES.map((c) => (
          <label
            key={c.id}
            className="flex items-start gap-2 rounded p-2 cursor-pointer"
            style={{ border: '1px solid ' + (c.id === choice ? 'var(--ph-color-accent)' : 'rgb(var(--ph-rgb-fg) / 0.1)') }}
          >
            <input type="radio" name="think" checked={c.id === choice} onChange={() => {
                setVerdict(null);
                onChoice(c.id);
              }} aria-label={c.title} />
            <span className="flex flex-col">
              <strong>{c.title}</strong>
              <span style={muted}>{c.detail}</span>
            </span>
          </label>
        ))}
      </div>

      {current.provider ? (
        <div className="flex flex-col gap-1">
          <label className="flex flex-col gap-1">
            {current.provider === 'google' ? 'Gemini API key' : 'OpenAI API key'}
            <input
              type="password"
              autoComplete="off"
              aria-label="API key"
              placeholder={hasKey ? 'A key is saved. Paste a new one to replace it.' : 'Paste your key'}
              value={keyDraft}
              onChange={(e) => onKeyDraft(e.target.value)}
              className="rounded px-2 py-1"
            />
          </label>
          <div className="flex items-center gap-2">
            <button type="button" onClick={() => void invoke('open_url', { url: current.keyUrl })}>
              Get a key
            </button>
            <button type="button" disabled={testing || (!keyDraft && !hasKey)} onClick={() => void test()}>
              {testing ? 'Testing…' : 'Test'}
            </button>
          </div>
          {verdict ? (
            <span role={verdict.ok ? 'status' : 'alert'} style={{ color: verdict.ok ? 'var(--ph-color-success, inherit)' : 'var(--ph-color-danger)' }}>
              {verdict.text}
            </span>
          ) : null}
          <span style={muted}>Your key is kept in Windows Credential Manager, never in a file.</span>
        </div>
      ) : (
        <div className="flex flex-col gap-1">
          {ollama === null ? (
            <span style={muted}>Looking for Ollama…</span>
          ) : ollama.running ? (
            <>
              <span role="status">Ollama is running{ollama.version ? ' (' + ollama.version + ')' : ''}.</span>
              {advice?.memory_gb ? (
                <span style={muted}>
                  This PC has {advice.memory_gb} GB of memory: {advice.recommended} suits it
                  {advice.larger ? '; ' + advice.larger + ' is smarter if you have the space' : ''}.
                </span>
              ) : null}
              {models.length ? <OllamaModels names={models} /> : null}
            </>
          ) : (
            <>
              <span>Ollama is not running. It is free and runs the model on this PC.</span>
              <div className="flex gap-2">
                <button type="button" onClick={() => void invoke('open_url', { url: 'https://ollama.com/download' })}>
                  Install Ollama
                </button>
                <button type="button" onClick={checkOllama}>
                  Check again
                </button>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
