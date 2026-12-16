// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { shellReducer, initialShell, useShellSessions, MAX_OUTPUT, MAX_TABS, type ShellEvent } from '../useShellSessions';

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;
const mockListen = listen as unknown as ReturnType<typeof vi.fn>;

const started = (id: number, risk = 'R1'): ShellEvent => ({ type: 'started', id, task_id: 1, title: 'Task ' + id, command: 'npm test', cwd: 'C:\\w', risk, origin: 'worker' });

describe('shellReducer', () => {
  it('opens by itself only on the first R2 command', () => {
    let s = shellReducer(initialShell, started(1, 'R1'));
    expect(s.open).toBe(false);
    s = shellReducer(s, started(2, 'R2'));
    expect(s.open).toBe(true);
    s = shellReducer(s, { type: 'toggle' });
    s = shellReducer(s, started(3, 'R2'));
    expect(s.open).toBe(false);
    expect(s.active).toBe(3);
  });

  it('appends output and keeps the newest part', () => {
    let s = shellReducer(initialShell, started(1));
    s = shellReducer(s, { type: 'output', id: 1, data: 'a'.repeat(MAX_OUTPUT) });
    s = shellReducer(s, { type: 'output', id: 1, data: 'END' });
    expect(s.tabs[0].output.length).toBe(MAX_OUTPUT);
    expect(s.tabs[0].output.endsWith('END')).toBe(true);
  });

  it('records how a command ended', () => {
    let s = shellReducer(initialShell, started(1));
    s = shellReducer(s, { type: 'ended', id: 1, end: 'waiting_for_input', exit_code: null, duration_ms: 5, prompt: 'Password:' });
    expect(s.tabs[0]).toMatchObject({ running: false, end: 'waiting_for_input', prompt: 'Password:' });
  });

  it('never closes a running tab and drops the oldest finished ones', () => {
    let s = shellReducer(initialShell, started(1));
    s = shellReducer(s, { type: 'close', id: 1 });
    expect(s.tabs).toHaveLength(1);
    for (let i = 2; i <= MAX_TABS + 3; i++) {
      s = shellReducer(s, started(i));
      s = shellReducer(s, { type: 'ended', id: i, end: 'exited', exit_code: 0, duration_ms: 1 });
    }
    expect(s.tabs).toHaveLength(MAX_TABS);
    expect(s.tabs[0].id).toBe(1);
    s = shellReducer(s, { type: 'close', id: MAX_TABS + 3 });
    expect(s.active).toBe(s.tabs[s.tabs.length - 1].id);
  });
});

describe('useShellSessions', () => {
  let cb: ((e: { payload: ShellEvent }) => void) | undefined;
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockResolvedValue(1);
    mockListen.mockReset();
    mockListen.mockImplementation(async (_n: string, h: (e: { payload: ShellEvent }) => void) => {
      cb = h;
      return () => {};
    });
  });

  it('follows events and counts running commands', async () => {
    const { result } = renderHook(() => useShellSessions());
    await waitFor(() => expect(cb).toBeDefined());
    expect(mockListen).toHaveBeenCalledWith('pointhand://shell', expect.any(Function));
    act(() => cb!({ payload: started(4) }));
    expect(result.current.running).toBe(1);
    act(() => cb!({ payload: { type: 'ended', id: 4, end: 'stopped', exit_code: null, duration_ms: 3 } }));
    expect(result.current.running).toBe(0);
  });

  it('Stop calls the backend', async () => {
    const { result } = renderHook(() => useShellSessions());
    await act(async () => result.current.stop(9));
    expect(mockInvoke).toHaveBeenCalledWith('stop_shell_command', { id: 9 });
  });
});
