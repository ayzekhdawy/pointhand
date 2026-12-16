// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Sound → Voice: the voice profile (Balanced = Gemini Live, Fast =
 * OpenAI Realtime, Local = Whisper + Ollama + Piper on this PC), the cloud
 * provider's API key (kept in Windows Credential Manager), the local models
 * (downloaded on request, size and licence shown first, SHA-256 checked) and
 * how many screen frames per second the provider gets.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import { Section } from '../components';
import { OllamaModels } from './OllamaModels';
import { UsageSection } from './UsageSection';

export interface LocalVoiceSettings {
  stt_model: string;
  language: string;
  ollama_model: string;
  vision_model: string;
}

export interface VoiceSettings {
  provider: string;
  max_fps: number;
  input_device: number | null;
  output_device: number | null;
  disclosure_version: number;
  local: LocalVoiceSettings;
  /** Ignore distant voices: "off", "normal" (default) or "strict". */
  speaker_filter: string;
  /** Sleep until "Hey Point" is heard (off by default). */
  wake_word?: boolean;
  /** Saying "dur" / "stop" stops every action at once (on by default). */
  spoken_stop?: boolean;
}

export interface LocalModel {
  id: string;
  kind: string;
  title: string;
  license: string;
  size: number;
  /** Bytes the download needs on disk, with room to unpack. */
  needs?: number;
  installed: boolean;
}

export const MODELS_EVENT = 'pointhand://voice-models';

export const VOICE_PROVIDERS: { id: string; key: string; profile: string; title: string; detail: string }[] = [
  {
    id: 'gemini_live',
    key: 'google',
    profile: 'Balanced',
    title: 'Gemini Live',
    detail: 'Google. Your voice and, while live screen is on, screen frames are sent to Google. Needs a Gemini API key.',
  },
  {
    id: 'openai_realtime',
    key: 'openai',
    profile: 'Fast',
    title: 'OpenAI Realtime',
    detail: 'OpenAI. Your voice and, while live screen is on, screen frames are sent to OpenAI. Uses your OpenAI API key.',
  },
  {
    id: 'local',
    key: '',
    profile: 'Local',
    title: 'Whisper + Ollama + Piper',
    detail: 'Everything runs on this PC: no API key, no internet once the models are downloaded. Needs Ollama running. Slower than the cloud providers.',
  },
];

const LOCAL_DEFAULTS: LocalVoiceSettings = {
  stt_model: 'whisper-small',
  language: 'tr',
  ollama_model: 'qwen2.5:3b',
  vision_model: '',
};

const DEFAULTS: VoiceSettings = {
  provider: 'gemini_live',
  max_fps: 1,
  input_device: null,
  output_device: null,
  disclosure_version: 0,
  local: LOCAL_DEFAULTS,
  speaker_filter: 'normal',
  wake_word: false,
  spoken_stop: true,
};

function withDefaults(s: Partial<VoiceSettings> | null | undefined): VoiceSettings {
  return { ...DEFAULTS, ...(s ?? {}), local: { ...LOCAL_DEFAULTS, ...(s?.local ?? {}) } };
}

export function formatSize(bytes: number): string {
  return bytes >= 1e9 ? (bytes / 1e9).toFixed(1) + ' GB' : Math.max(1, Math.round(bytes / 1e6)) + ' MB';
}

/** The models the chosen local settings need. */
export function neededModels(local: LocalVoiceSettings): string[] {
  return [local.stt_model, 'piper-runtime', local.language === 'en' ? 'voice-en' : 'voice-tr'];
}

function LocalModels({ local, ids, label = 'Local voice models' }: { local: LocalVoiceSettings; ids?: string[]; label?: string }) {
  const [models, setModels] = useState<LocalModel[] | null>(null);
  const [free, setFree] = useState<number | null>(null);
  const [progress, setProgress] = useState<Record<string, number>>({});
  const [failed, setFailed] = useState<string | null>(null);

  async function refresh() {
    try {
      const got = await Promise.resolve().then(() =>
        invoke<LocalModel[] | { models?: LocalModel[]; free?: number | null }>('voice_models'),
      );
      const list = Array.isArray(got) ? got : got?.models;
      setModels(Array.isArray(list) ? list : []);
      setFree(!Array.isArray(got) && typeof got?.free === 'number' ? got.free : null);
    } catch (e) {
      setFailed(String(e));
    }
  }

  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    void refresh();
    Promise.resolve()
      .then(() =>
        listen<{ event?: string; id?: string; done?: number; total?: number; message?: string }>(MODELS_EVENT, (e) => {
          const p = e.payload ?? {};
          const id = typeof p.id === 'string' ? p.id : '';
          if (p.event === 'progress' && id && p.total) {
            setProgress((old) => ({ ...old, [id]: Math.floor(((p.done ?? 0) * 100) / (p.total ?? 1)) }));
          } else if (p.event === 'done' || p.event === 'error') {
            setProgress((old) => {
              const next = { ...old };
              delete next[id];
              return next;
            });
            setFailed(p.event === 'error' ? String(p.message ?? 'download failed') : null);
            void refresh();
          }
        }),
      )
      .then((u) => {
        if (live) unlisten = u;
        else u?.();
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, []);

  async function download(id: string) {
    setFailed(null);
    setProgress((old) => ({ ...old, [id]: 0 }));
    try {
      await invoke('voice_download_model', { id });
    } catch (e) {
      setFailed(String(e));
      setProgress((old) => {
        const next = { ...old };
        delete next[id];
        return next;
      });
    }
  }

  const needed = ids ?? neededModels(local);
  const shown = (models ?? []).filter((m) => needed.includes(m.id));
  return (
    <div className="flex flex-col gap-1" aria-label={label}>
      {models === null && !failed ? <span>Checking local models…</span> : null}
      {shown.map((m) => (
        <div key={m.id} className="flex items-center gap-2">
          <span className="flex-1 min-w-0">
            <span className="font-medium">{m.title}</span>{' '}
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              {formatSize(m.size)} · {m.license}
            </span>
          </span>
          {m.installed ? (
            <span role="status">Installed</span>
          ) : m.id in progress ? (
            <span role="status">{progress[m.id]}%</span>
          ) : free !== null && (m.needs ?? m.size) > free ? (
            <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
              Not enough disk space
            </span>
          ) : (
            <button
              type="button"
              className="px-2 py-1 rounded-md cursor-pointer bg-primary text-neutral"
              aria-label={'Download ' + m.title + ' (' + formatSize(m.size) + ')'}
              onClick={() => void download(m.id)}
            >
              Download {formatSize(m.size)}
            </button>
          )}
        </div>
      ))}
      {free !== null ? <span>{formatSize(free)} free on this disk</span> : null}
      <span style={{ color: 'var(--ph-color-text-secondary)' }}>
        Downloads come from Hugging Face and GitHub at fixed versions; each file is checked against its SHA-256 before
        it is used. After that the local mode needs no internet.
      </span>
      {failed ? (
        <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
          {failed}
        </span>
      ) : null}
    </div>
  );
}

export function VoiceSection() {
  const [settings, setSettings] = useState<VoiceSettings>(DEFAULTS);
  const [hasKey, setHasKey] = useState(false);
  const [key, setKey] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [tasksLocal, setTasksLocal] = useState(false);
  const provider = VOICE_PROVIDERS.find((p) => p.id === settings.provider) ?? VOICE_PROVIDERS[0];
  const local = provider.id === 'local';

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<VoiceSettings>('get_voice_settings'))
      .then((s) => {
        if (live && s) setSettings(withDefaults(s));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    if (!provider.key) return;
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
      setSettings(withDefaults(s ?? next));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  function saveLocal(patch: Partial<LocalVoiceSettings>) {
    void save({ ...settings, local: { ...settings.local, ...patch } });
  }

  async function keepTasksLocal() {
    try {
      await invoke('set_role_providers', {
        settings: { background: { provider: 'ollama', model: settings.local.ollama_model, base_url: '' } },
      });
      setTasksLocal(true);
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
    <>
    <Section heading="Voice">
      <div className="flex flex-col gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
        <div role="radiogroup" aria-label="Voice profile" className="flex flex-col gap-2">
          {VOICE_PROVIDERS.map((p) => (
            <label key={p.id} className="flex items-start gap-2">
              <input
                type="radio"
                name="voice-provider"
                aria-label={p.profile + ': ' + p.title}
                checked={settings.provider === p.id}
                onChange={() => void save({ ...settings, provider: p.id })}
              />
              <span className="flex flex-col">
                <span className="font-medium">
                  {p.profile} · {p.title}
                </span>
                <span style={{ color: 'var(--ph-color-text-secondary)' }}>{p.detail}</span>
              </span>
            </label>
          ))}
        </div>
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          Background tasks use the provider set in Settings → Agent → Provider per role.
        </span>
        {local ? (
          <span className="flex items-center gap-2">
            <button
              type="button"
              className="px-2 py-1 rounded-md cursor-pointer border border-surface-border"
              onClick={() => void keepTasksLocal()}
            >
              Run background tasks on Ollama too
            </button>
            {tasksLocal ? <span role="status">Background tasks now use Ollama ({settings.local.ollama_model}).</span> : null}
          </span>
        ) : null}
        {local ? (
          <>
            <label className="flex items-center gap-2">
              <span>Language</span>
              <select
                aria-label="Local voice language"
                value={settings.local.language}
                onChange={(e) => saveLocal({ language: e.target.value })}
                className="px-2 py-1 rounded-md border border-surface-border bg-transparent"
              >
                <option value="tr">Türkçe</option>
                <option value="en">English</option>
              </select>
            </label>
            <label className="flex items-center gap-2">
              <span>Speech recognition</span>
              <select
                aria-label="Speech recognition model"
                value={settings.local.stt_model}
                onChange={(e) => saveLocal({ stt_model: e.target.value })}
                className="px-2 py-1 rounded-md border border-surface-border bg-transparent"
              >
                <option value="whisper-small">Whisper small (accurate, recommended)</option>
                <option value="whisper-base">Whisper base (smaller, more mistakes)</option>
              </select>
            </label>
            <label className="flex items-center gap-2">
              <span>Ollama model</span>
              <input
                aria-label="Ollama model"
                defaultValue={settings.local.ollama_model}
                key={'m-' + settings.local.ollama_model}
                onBlur={(e) => {
                  if (e.target.value.trim() && e.target.value.trim() !== settings.local.ollama_model) {
                    saveLocal({ ollama_model: e.target.value.trim() });
                  }
                }}
                className="flex-1 min-w-0 px-2 py-1 rounded-md border border-surface-border bg-transparent"
              />
            </label>
            <label className="flex items-center gap-2">
              <span>Vision model (optional)</span>
              <input
                aria-label="Ollama vision model"
                placeholder="none: no screen frames"
                defaultValue={settings.local.vision_model}
                key={'v-' + settings.local.vision_model}
                onBlur={(e) => {
                  if (e.target.value.trim() !== settings.local.vision_model) saveLocal({ vision_model: e.target.value.trim() });
                }}
                className="flex-1 min-w-0 px-2 py-1 rounded-md border border-surface-border bg-transparent"
              />
            </label>
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              Ollama must be running on this PC (ollama.com). The model needs tool support. A vision model, if set, is used instead and gets the screen frames.
            </span>
            <OllamaModels names={[settings.local.ollama_model, settings.local.vision_model]} />
            <LocalModels local={settings.local} />
          </>
        ) : (
          <>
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
              <button
                type="button"
                className="px-2 py-1 rounded-md cursor-pointer bg-primary text-neutral"
                onClick={() => void saveKey()}
                disabled={!key.trim()}
              >
                Save
              </button>
            </label>
            {saved ? <span role="status">Key saved.</span> : null}
          </>
        )}
        {!local || settings.local.vision_model ? (
          <>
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
              The provider never gets more than its own limit (Gemini Live: 1 per second). Frames are only sent while live
              screen is on. Audio and frames are never saved by PointHand.
            </span>
          </>
        ) : null}
        <label className="flex items-center gap-2">
          <span>Ignore distant voices</span>
          <select
            aria-label="Ignore distant voices"
            value={settings.speaker_filter}
            onChange={(e) => void save({ ...settings, speaker_filter: e.target.value })}
            className="px-2 py-1 rounded-md border border-surface-border bg-transparent"
          >
            <option value="off">Off</option>
            <option value="normal">Normal (recommended)</option>
            <option value="strict">Strict (noisy room)</option>
          </select>
        </label>
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          Only your voice at the PC is heard; a TV or people across the room are treated as silence. If PointHand misses
          what you say, choose Off or move closer to the microphone.
        </span>
        <div className="flex flex-col gap-1 pt-2" aria-label="Hands-free">
          <span className="font-medium">Hands-free</span>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              aria-label="Wake word"
              checked={settings.wake_word === true}
              onChange={(e) => void save({ ...settings, wake_word: e.target.checked })}
            />
            <span>Wake with &quot;Hey Point&quot;</span>
          </label>
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>
            The microphone stays on but nothing leaves this PC until you say &quot;Hey Point&quot;. It goes back to sleep
            after a few quiet seconds.
          </span>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              aria-label="Spoken stop"
              checked={settings.spoken_stop !== false}
              onChange={(e) => void save({ ...settings, spoken_stop: e.target.checked })}
            />
            <span>Stop when I say &quot;dur&quot; or &quot;stop&quot;</span>
          </label>
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>
            Every action stops at once, even mid-sentence; then give the next command.
          </span>
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>
            Both listen on this PC with a Whisper model (the dictation model is enough).
          </span>
        </div>
        <div className="flex flex-col gap-1 pt-2" aria-label="Dictation">
          <span className="font-medium">Dictation</span>
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>
            The pen next to the mic types what you say into the field you are in. It runs on this PC with Whisper (no
            internet, no key) and never types into password fields.
          </span>
          {local ? (
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>Uses the language and speech model above.</span>
          ) : (
            <>
              <label className="flex items-center gap-2">
                <span>Language</span>
                <select
                  aria-label="Dictation language"
                  value={settings.local.language}
                  onChange={(e) => saveLocal({ language: e.target.value })}
                  className="px-2 py-1 rounded-md border border-surface-border bg-transparent"
                >
                  <option value="tr">Türkçe</option>
                  <option value="en">English</option>
                </select>
              </label>
              <LocalModels local={settings.local} ids={[settings.local.stt_model]} label="Dictation model" />
            </>
          )}
        </div>
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
    <UsageSection />
    </>
  );
}
