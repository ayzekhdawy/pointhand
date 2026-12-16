// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { useCallback, useEffect, useReducer } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export type ShellEnd = 'exited' | 'timed_out' | 'stopped' | 'waiting_for_input';

export type ShellEvent =
  | { type: 'started'; id: number; task_id: number | null; title: string; command: string; cwd: string; risk: string; origin: string }
  | { type: 'output'; id: number; data: string }
  | { type: 'ended'; id: number; end: ShellEnd; exit_code: number | null; duration_ms: number; prompt?: string };

export interface ShellTab {
  id: number;
  title: string;
  command: string;
  cwd: string;
  risk: string;
  origin: string;
  output: string;
  running: boolean;
  end?: ShellEnd;
  exitCode?: number | null;
  prompt?: string;
}

export interface ShellState {
  tabs: ShellTab[];
  active: number | null;
  open: boolean;
  pinned: boolean;
  /** The pane already opened by itself once this session. */
  autoOpened: boolean;
}

/** Characters of output kept per command (the newest). */
export const MAX_OUTPUT = 200_000;
/** Finished commands kept as tabs. */
export const MAX_TABS = 12;

export const initialShell: ShellState = { tabs: [], active: null, open: false, pinned: false, autoOpened: false };

export type ShellAction =
  | ShellEvent
  | { type: 'select'; id: number }
  | { type: 'close'; id: number }
  | { type: 'toggle' }
  | { type: 'pin'; pinned: boolean };

export function shellReducer(state: ShellState, a: ShellAction): ShellState {
  switch (a.type) {
    case 'started': {
      const tab: ShellTab = { id: a.id, title: a.title, command: a.command, cwd: a.cwd, risk: a.risk, origin: a.origin, output: '', running: true };
      let tabs = [...state.tabs.filter((t) => t.id !== a.id), tab];
      while (tabs.length > MAX_TABS) {
        const i = tabs.findIndex((t) => !t.running);
        if (i < 0) break;
        tabs = tabs.filter((_, j) => j !== i);
      }
      // Opens by itself on the first R2 command of the session.
      const autoOpen = a.risk === 'R2' && !state.autoOpened;
      return { ...state, tabs, active: a.id, open: state.open || autoOpen, autoOpened: state.autoOpened || autoOpen };
    }
    case 'output':
      return {
        ...state,
        tabs: state.tabs.map((t) => (t.id === a.id ? { ...t, output: (t.output + a.data).slice(-MAX_OUTPUT) } : t)),
      };
    case 'ended':
      return {
        ...state,
        tabs: state.tabs.map((t) => (t.id === a.id ? { ...t, running: false, end: a.end, exitCode: a.exit_code, prompt: a.prompt } : t)),
      };
    case 'select':
      return { ...state, active: a.id, open: true };
    case 'close': {
      const tabs = state.tabs.filter((t) => t.id !== a.id || t.running);
      const active = tabs.some((t) => t.id === state.active) ? state.active : (tabs[tabs.length - 1]?.id ?? null);
      return { ...state, tabs, active, open: state.open && tabs.length > 0 };
    }
    case 'toggle':
      return { ...state, open: !state.open };
    case 'pin':
      return { ...state, pinned: a.pinned };
    default:
      return state;
  }
}

/** Commands and their output from pointhand://shell. */
export function useShellSessions() {
  const [state, dispatch] = useReducer(shellReducer, initialShell);
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    listen<ShellEvent>('pointhand://shell', (e) => {
      if (e.payload && typeof e.payload === 'object') dispatch(e.payload);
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
  const stop = useCallback(async (id: number | null) => {
    try {
      await invoke('stop_shell_command', { id });
    } catch {
      // no runner
    }
  }, []);
  const running = state.tabs.filter((t) => t.running).length;
  return { state, dispatch, stop, running };
}
