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
});
