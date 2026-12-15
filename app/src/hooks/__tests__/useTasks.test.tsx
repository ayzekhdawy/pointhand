// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useTasks, isFinished, LIVE_CHARS } from '../useTasks';

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;
const mockListen = listen as unknown as ReturnType<typeof vi.fn>;

const rec = (id: number, state: string) => ({ id, title: 't', goal: 'g', state, provider: 'ollama', created_at: 1, updated_at: 1, last_note: null, result_summary: null });

describe('useTasks', () => {
  let handler: (() => void) | undefined;
  let textHandler: ((e: { payload: { task_id: number; delta: string } }) => void) | undefined;
  let tasks = [rec(1, 'running'), rec(2, 'done')];
  const unlisten = vi.fn();

  beforeEach(() => {
    tasks = [rec(1, 'running'), rec(2, 'done')];
    unlisten.mockReset();
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'list_tasks') return tasks;
      if (cmd === 'pending_questions') return [{ id: 5, task_id: 1, question: 'q', options: [] }];
      return undefined;
    });
    mockListen.mockReset();
    mockListen.mockImplementation(async (name: string, cb: () => void) => {
      if (name === 'pointhand://task-text') textHandler = cb as unknown as typeof textHandler;
      else handler = cb;
      return unlisten;
    });
  });

  it('loads the board and keeps only open tasks active', async () => {
    const { result } = renderHook(() => useTasks());
    await waitFor(() => expect(result.current.tasks).toHaveLength(2));
    expect(result.current.active.map((t) => t.id)).toEqual([1]);
    expect(result.current.questions).toHaveLength(1);
    expect(mockListen).toHaveBeenCalledWith('pointhand://tasks', expect.any(Function));
  });

  it('refreshes on task events and after commands', async () => {
    const { result, unmount } = renderHook(() => useTasks());
    await waitFor(() => expect(result.current.tasks).toHaveLength(2));
    tasks = [rec(1, 'cancelled')];
    act(() => handler?.());
    await waitFor(() => expect(result.current.active).toHaveLength(0));
    await act(async () => {
      await result.current.cancel(1);
      await result.current.pause(1);
      await result.current.resume(1);
      await result.current.answer(1, 'yes');
      await result.current.stopAll();
    });
    expect(mockInvoke).toHaveBeenCalledWith('cancel_task', { taskId: 1 });
    expect(mockInvoke).toHaveBeenCalledWith('pause_task', { taskId: 1 });
    expect(mockInvoke).toHaveBeenCalledWith('resume_task', { taskId: 1 });
    expect(mockInvoke).toHaveBeenCalledWith('answer_worker', { taskId: 1, answer: 'yes' });
    expect(mockInvoke).toHaveBeenCalledWith('stop_all_tasks', undefined);
    unmount();
    expect(unlisten).toHaveBeenCalled();
  });

  it('stays empty when there is no task board', async () => {
    mockInvoke.mockRejectedValue(new Error('unknown command'));
    mockListen.mockRejectedValue(new Error('no events'));
    const { result } = renderHook(() => useTasks());
    await act(async () => {
      await result.current.refresh();
    });
    expect(result.current.tasks).toEqual([]);
    expect(isFinished('failed')).toBe(true);
    expect(isFinished('paused')).toBe(false);
  });

  it('keeps the last streamed text per task', async () => {
    const { result } = renderHook(() => useTasks());
    await waitFor(() => expect(textHandler).toBeDefined());
    act(() => textHandler?.({ payload: { task_id: 1, delta: 'Hello ' } }));
    act(() => textHandler?.({ payload: { task_id: 1, delta: 'x'.repeat(200) } }));
    expect(result.current.live[1]).toHaveLength(LIVE_CHARS);
    expect(result.current.live[1].endsWith('x')).toBe(true);
  });

  it('tracks takeovers and pauses or resumes everything', async () => {
    tasks = [rec(1, 'paused'), rec(3, 'paused')];
    const { result } = renderHook(() => useTasks());
    await waitFor(() => expect(result.current.active).toHaveLength(2));
    expect(result.current.allPaused).toBe(true);
    expect(result.current.takenOver).toBe(false);
    const fire = handler as unknown as (e: { payload: Record<string, unknown> }) => void;
    act(() => fire({ payload: { type: 'user_takeover', task_id: 1, paused: true } }));
    act(() => fire({ payload: { type: 'user_takeover', task_id: 3, paused: true } }));
    await waitFor(() => expect(result.current.takenOver).toBe(true));
    act(() => fire({ payload: { type: 'user_takeover', task_id: 1, paused: false } }));
    expect(result.current.takenOver).toBe(true);
    act(() => fire({ payload: { type: 'task_finished', task_id: 3, success: false, summary: '' } }));
    await waitFor(() => expect(result.current.takenOver).toBe(false));
    await act(async () => {
      await result.current.pauseAll();
      await result.current.resumeAll();
    });
    expect(mockInvoke).toHaveBeenCalledWith('pause_all_tasks', undefined);
    expect(mockInvoke).toHaveBeenCalledWith('resume_all_tasks', undefined);
  });
});
