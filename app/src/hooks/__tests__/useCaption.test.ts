// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { emitTauriEvent } from '../../testUtils/mocks/tauri';
import { useCaption, CAPTION_EVENT, CAPTION_MS } from '../useCaption';

describe('useCaption', () => {
  it('shows each caption for a moment, then clears it', async () => {
    vi.useFakeTimers();
    try {
      const { result } = renderHook(() => useCaption());
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });
      act(() => emitTauriEvent(CAPTION_EVENT, { text: 'Clicking "Send"' }));
      expect(result.current).toBe('Clicking "Send"');
      act(() => emitTauriEvent(CAPTION_EVENT, { text: 42 }));
      expect(result.current).toBe('Clicking "Send"');
      act(() => vi.advanceTimersByTime(CAPTION_MS + 10));
      expect(result.current).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('translates captions that carry a key', async () => {
    localStorage.setItem('pointhand.locale', 'tr');
    try {
      const { result } = renderHook(() => useCaption());
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });
      act(() =>
        emitTauriEvent(CAPTION_EVENT, {
          text: 'Typing 5 characters into "Subject"',
          key: 'caption.typeTarget',
          vars: { n: '5', target: 'Subject' },
        }),
      );
      expect(result.current).toBe('"Subject" alanına 5 karakter yazılıyor');
      act(() =>
        emitTauriEvent(CAPTION_EVENT, { text: 'wait', key: 'agent.stop', vars: {} }),
      );
      expect(result.current).toBe('wait');
    } finally {
      localStorage.removeItem('pointhand.locale');
    }
  });
});
