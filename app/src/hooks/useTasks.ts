// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export type TaskState =
  | 'queued'
  | 'running'
  | 'waiting_user'
  | 'paused'
  | 'done'
  | 'failed'
  | 'cancelled';

export interface TaskRecord {
  id: number;
  title: string;
  goal: string;
  state: TaskState;
  provider: string;
  created_at: number;
  updated_at: number;
  last_note: string | null;
  result_summary: string | null;
}

export interface PendingQuestion {
  id: number;
  task_id: number;
  question: string;
  options: string[];
}

/** Characters of streamed text kept per task. */
export const LIVE_CHARS = 160;

const FINISHED: TaskState[] = ['done', 'failed', 'cancelled'];

export const isFinished = (s: TaskState) => FINISHED.includes(s);

/** The coordinator's task board, kept fresh from `pointhand://tasks`. */
export function useTasks() {
  const [tasks, setTasks] = useState<TaskRecord[]>([]);
  const [questions, setQuestions] = useState<PendingQuestion[]>([]);
  const [live, setLive] = useState<Record<number, string>>({});
  /** Tasks waiting because the user took the mouse or keyboard. */
  const [takenOver, setTakenOver] = useState<number[]>([]);

  const refresh = useCallback(async () => {
    try {
      const [t, q] = await Promise.all([
        invoke<TaskRecord[]>('list_tasks'),
        invoke<PendingQuestion[]>('pending_questions'),
      ]);
      setTasks(Array.isArray(t) ? t : []);
      setQuestions(Array.isArray(q) ? q : []);
    } catch {
      // No task board (not Windows, or still starting).
    }
  }, []);

  // Model text as it streams in, per task (kept short, never stored).
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    listen<{ task_id: number; delta: string }>('pointhand://task-text', (e) => {
      const { task_id, delta } = e.payload ?? { task_id: -1, delta: '' };
      setLive((prev) => ({ ...prev, [task_id]: ((prev[task_id] ?? '') + delta).slice(-LIVE_CHARS) }));
    })
      .then((u) => {
        if (alive) unlisten = u;
        else u();
      })
      .catch(() => {});
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    void refresh();
    listen<{ type?: string; task_id?: number; paused?: boolean }>('pointhand://tasks', (e) => {
      const ev = e?.payload;
      if (ev && typeof ev.task_id === 'number') {
        const id = ev.task_id;
        if (ev.type === 'user_takeover') {
          setTakenOver((prev) => (ev.paused ? [...prev.filter((x) => x !== id), id] : prev.filter((x) => x !== id)));
        } else if (ev.type === 'task_finished') {
          setTakenOver((prev) => prev.filter((x) => x !== id));
        }
      }
      void refresh();
    })
      .then((u) => {
        if (alive) unlisten = u;
        else u();
      })
      .catch(() => {});
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [refresh]);

  const call = useCallback(
    async (cmd: string, args?: Record<string, unknown>) => {
      try {
        await invoke(cmd, args);
      } finally {
        void refresh();
      }
    },
    [refresh],
  );

  const active = tasks.filter((t) => !isFinished(t.state));
  return {
    tasks,
    active,
    takenOver: takenOver.length > 0,
    allPaused: active.length > 0 && active.every((t) => t.state === 'paused'),
    questions,
    live,
    refresh,
    cancel: (taskId: number) => call('cancel_task', { taskId }),
    pause: (taskId: number) => call('pause_task', { taskId }),
    resume: (taskId: number) => call('resume_task', { taskId }),
    stopAll: () => call('stop_all_tasks'),
    pauseAll: () => call('pause_all_tasks'),
    resumeAll: () => call('resume_all_tasks'),
    answer: (taskId: number, answer: string) => call('answer_worker', { taskId, answer }),
  };
}
