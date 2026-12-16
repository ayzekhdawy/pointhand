// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';
import { invoke, emitTauriEvent } from '../../testUtils/mocks/tauri';
import { useDevMode, toDevMode, devActive, DEV_OFF, DEVMODE_EVENT } from '../useDevMode';

describe('useDevMode', () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(async () => undefined);
  });

  it('reads only well-formed values; switches need the master', () => {
    expect(toDevMode(null)).toEqual(DEV_OFF);
    expect(toDevMode({ enabled: false, switches: { no_countdown: true } })).toEqual(DEV_OFF);
    const m = toDevMode({ enabled: true, switches: { no_countdown: true, bogus: true, shell_deletes: 'yes' } });
    expect(m.switches.no_countdown).toBe(true);
    expect(m.switches.shell_deletes).toBe(false);
    expect(Object.keys(m.switches)).not.toContain('bogus');
    expect(devActive(m)).toBe(true);
    expect(devActive({ ...DEV_OFF, enabled: true })).toBe(false);
  });

  it('loads the mode and follows the change event', async () => {
    invoke.mockImplementation(async (cmd: string) =>
      cmd === 'get_dev_mode' ? { enabled: true, switches: { shell_deletes: true } } : undefined,
    );
    const { result } = renderHook(() => useDevMode());
    await waitFor(() => expect(result.current.switches.shell_deletes).toBe(true));
    act(() => emitTauriEvent(DEVMODE_EVENT, DEV_OFF));
    expect(result.current).toEqual(DEV_OFF);
  });

  it('stays off when the app is unavailable', async () => {
    invoke.mockImplementation(async () => {
      throw new Error('no app');
    });
    const { result } = renderHook(() => useDevMode());
    await act(async () => {});
    expect(result.current).toEqual(DEV_OFF);
    expect(vi.isMockFunction(invoke)).toBe(true);
  });
});
