// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Realtime voice: status, live transcript and start/stop/mute. Audio never
 * reaches the UI; only the state and the transcript line do.
 */

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export const VOICE_EVENT = 'pointhand://voice';
export const TRANSCRIPT_EVENT = 'pointhand://voice-transcript';
export const TRANSCRIPT_MS = 4000;

export type VoiceStateName =
  | 'off'
  | 'connecting'
  | 'listening'
  | 'thinking'
  | 'acting'
  | 'paused'
  | 'error';

export interface VoiceState {
  state: VoiceStateName;
  message?: string;
  /** Short reason the UI can translate, e.g. "ollama_not_running". */
  code?: string;
}

export interface VoiceStatus {
  state: VoiceState;
  provider: string;
  provider_name: string;
  disclosed: boolean;
  has_key: boolean;
  installed: boolean;
  /** False for the local mode (Whisper + Ollama + Piper on this PC). */
  needs_key?: boolean;
  /** Local mode: models still to download. */
  missing_models?: string[];
}

const NAMES: VoiceStateName[] = ['off', 'connecting', 'listening', 'thinking', 'acting', 'paused', 'error'];

export function toVoiceState(v: unknown): VoiceState {
  const o = (v && typeof v === 'object' ? v : {}) as { state?: unknown; message?: unknown; code?: unknown };
  const state = NAMES.includes(o.state as VoiceStateName) ? (o.state as VoiceStateName) : 'off';
  const out: VoiceState = { state };
  if (typeof o.message === 'string') out.message = o.message.slice(0, 200);
  if (typeof o.code === 'string' && /^[a-z_]{1,40}$/.test(o.code)) out.code = o.code;
  return out;
}

export type StartResult = 'started' | 'disclosure' | 'no_key' | 'not_installed' | 'models_missing' | 'error';
const NOTICES = ['disclosure', 'no_key', 'not_installed', 'models_missing'] as const;

export function useVoice() {
  const [status, setStatus] = useState<VoiceStatus | null>(null);
  const [state, setState] = useState<VoiceState>({ state: 'off' });
  const [transcript, setTranscript] = useState<string | null>(null);
  const [muted, setMuted] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const s = await Promise.resolve().then(() => invoke<VoiceStatus>('voice_status'));
      if (s) {
        setStatus(s);
        setState(toVoiceState(s.state));
      }
    } catch {
      // Voice is unavailable on this build.
    }
  }, []);

  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const unlisten: (() => void)[] = [];
    void refresh();
    Promise.resolve()
      .then(() =>
        Promise.all([
          listen<unknown>(VOICE_EVENT, (e) => setState(toVoiceState(e.payload))),
          listen<{ text?: unknown; final?: unknown }>(TRANSCRIPT_EVENT, (e) => {
            const text = typeof e.payload?.text === 'string' ? e.payload.text.slice(-160) : '';
            if (!text) return;
            setTranscript(text);
            clearTimeout(timer);
            timer = setTimeout(() => setTranscript(null), TRANSCRIPT_MS);
          }),
        ]),
      )
      .then((us) => {
        for (const u of us) {
          if (!u) continue;
          if (live) unlisten.push(u);
          else u();
        }
      })
      .catch(() => undefined);
    return () => {
      live = false;
      clearTimeout(timer);
      for (const u of unlisten) u();
    };
  }, [refresh]);

  const start = useCallback(async (): Promise<StartResult> => {
    try {
      await invoke('voice_start');
      setMuted(false);
      return 'started';
    } catch (e) {
      const why = String(e);
      const notice = NOTICES.find((n) => n === why);
      if (notice) return notice;
      setState({ state: 'error', message: why.slice(0, 200) });
      return 'error';
    }
  }, []);

  const stop = useCallback(async () => {
    try {
      await invoke('voice_stop');
    } finally {
      setState({ state: 'off' });
      setTranscript(null);
    }
  }, []);

  const toggleMute = useCallback(async () => {
    const next = !muted;
    try {
      await invoke('voice_mute', { on: next });
      setMuted(next);
    } catch {
      // Not running.
    }
  }, [muted]);

  const acceptDisclosure = useCallback(async () => {
    await invoke('voice_ack_disclosure');
    await refresh();
  }, [refresh]);

  return { status, state, transcript, muted, start, stop, toggleMute, acceptDisclosure, refresh };
}
