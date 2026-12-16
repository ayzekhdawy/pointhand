// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { invoke, emitTauriEvent } from '../../testUtils/mocks/tauri';
import { useVoice, toVoiceState, VOICE_EVENT, TRANSCRIPT_EVENT, TRANSCRIPT_MS, NOTICE_EVENT, NOTICE_MS } from '../useVoice';

const STATUS = {
  state: { state: 'off' },
  provider: 'gemini_live',
  provider_name: 'Gemini Live',
  disclosed: false,
  has_key: true,
  installed: true,
};

async function settle() {
  await act(async () => {
    for (let i = 0; i < 5; i++) await Promise.resolve();
  });
}

describe('useVoice', () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it('parses states defensively', () => {
    expect(toVoiceState({ state: 'listening' })).toEqual({ state: 'listening' });
    expect(toVoiceState({ state: 'bogus' })).toEqual({ state: 'off' });
    expect(toVoiceState(null)).toEqual({ state: 'off' });
    expect(toVoiceState({ state: 'error', message: 'x' })).toEqual({ state: 'error', message: 'x' });
    expect(toVoiceState({ state: 'error', message: 'x', code: 'ollama_not_running' })).toEqual({
      state: 'error',
      message: 'x',
      code: 'ollama_not_running',
    });
    expect(toVoiceState({ state: 'error', code: '<b>' })).toEqual({ state: 'error' });
  });

  it('follows state events and shows the transcript for a moment', async () => {
    vi.useFakeTimers();
    try {
      invoke.mockImplementation(async (cmd: string) => (cmd === 'voice_status' ? STATUS : undefined));
      const { result } = renderHook(() => useVoice());
      await settle();
      expect(result.current.status?.provider_name).toBe('Gemini Live');
      act(() => emitTauriEvent(VOICE_EVENT, { state: 'thinking' }));
      expect(result.current.state.state).toBe('thinking');
      act(() => emitTauriEvent(TRANSCRIPT_EVENT, { text: 'Paint aç', final: false }));
      expect(result.current.transcript).toBe('Paint aç');
      act(() => vi.advanceTimersByTime(TRANSCRIPT_MS + 10));
      expect(result.current.transcript).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('reports why voice could not start', async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'voice_status') return STATUS;
      if (cmd === 'voice_start') throw 'disclosure';
      return undefined;
    });
    const { result } = renderHook(() => useVoice());
    await settle();
    let r = '';
    await act(async () => {
      r = await result.current.start();
    });
    expect(r).toBe('disclosure');
  });

  it('starts dictation and shows why text was not typed, never the text', async () => {
    vi.useFakeTimers();
    try {
      invoke.mockImplementation(async (cmd: string) => (cmd === 'voice_status' ? STATUS : undefined));
      const { result } = renderHook(() => useVoice());
      await settle();
      await act(async () => {
        await result.current.dictate();
      });
      expect(invoke).toHaveBeenCalledWith('voice_start', { mode: 'dictation' });
      expect(result.current.mode).toBe('dictation');
      act(() => emitTauriEvent(NOTICE_EVENT, { code: 'dictation_refused', text: 'secret' }));
      expect(result.current.notice).toBe('dictation_refused');
      act(() => emitTauriEvent(NOTICE_EVENT, { code: '<script>' }));
      expect(result.current.notice).toBe('dictation_refused');
      act(() => vi.advanceTimersByTime(NOTICE_MS + 10));
      expect(result.current.notice).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});
