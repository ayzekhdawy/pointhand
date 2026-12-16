// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Shell tab: the command log (every shell command and every native delete or
 * program stop, secrets masked). View, export and clear.
 */

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';

export interface CommandLogEntry {
  id: number;
  ts: number;
  task_id: number | null;
  origin: string;
  tool: string;
  command: string;
  cwd: string;
  risk: string;
  decision: string;
  exit_code: number | null;
  duration_ms: number | null;
}

const btn = 'px-2 py-1 rounded-md text-xs font-medium cursor-pointer';
const btnStyle = { background: 'rgb(var(--ph-rgb-fg) / 0.08)', color: 'var(--ph-color-text)' };

function when(ts: number): string {
  const d = new Date(ts);
  return isNaN(d.getTime()) ? '' : d.toLocaleString();
}

/** Saves text as a file through the browser's download. */
export function saveText(name: string, text: string, type: string): void {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function CommandLogSection() {
  const [entries, setEntries] = useState<CommandLogEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [armed, setArmed] = useState(false);

  const load = useCallback(async () => {
    try {
      const list = await invoke<CommandLogEntry[]>('list_command_log', { limit: 100, offset: 0 });
      setEntries(Array.isArray(list) ? list : []);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function exportAs(format: 'json' | 'csv') {
    try {
      const text = await invoke<string>('export_command_log', { format });
      saveText('pointhand-command-log.' + format, text, format === 'csv' ? 'text/csv' : 'application/json');
    } catch (e) {
      setError(String(e));
    }
  }

  async function clearLog() {
    if (!armed) {
      setArmed(true);
      return;
    }
    setArmed(false);
    try {
      await invoke('clear_command_log');
      await load();
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <Section heading="Command log">
      <div className="flex flex-col gap-2">
        <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
          Every shell command and every file delete or program stop, with its risk class and your decision. Passwords and tokens are masked. Stored only on this PC.
        </span>
        <div className="flex gap-2">
          <button type="button" className={btn} style={btnStyle} onClick={() => void load()}>Refresh</button>
          <button type="button" className={btn} style={btnStyle} onClick={() => void exportAs('json')}>Export JSON</button>
          <button type="button" className={btn} style={btnStyle} onClick={() => void exportAs('csv')}>Export CSV</button>
          <button type="button" className={btn} style={btnStyle} onClick={() => void clearLog()}>
            {armed ? 'Click again to clear' : 'Clear log'}
          </button>
        </div>
        {error ? <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>{error}</span> : null}
        {entries.length === 0 ? (
          <span className="text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>Nothing logged yet.</span>
        ) : (
          <table className="text-xs w-full" style={{ color: 'var(--ph-color-text)' }}>
            <thead>
              <tr className="text-left" style={{ color: 'var(--ph-color-text-secondary)' }}>
                <th>When</th><th>From</th><th>Risk</th><th>Decision</th><th>Command</th><th>Exit</th>
              </tr>
            </thead>
            <tbody>
              {entries.map((e) => (
                <tr key={e.id}>
                  <td className="whitespace-nowrap pr-2">{when(e.ts)}</td>
                  <td className="pr-2">{e.origin}</td>
                  <td className="pr-2">{e.risk}</td>
                  <td className="pr-2">{e.decision}</td>
                  <td className="font-mono break-all pr-2" title={e.cwd}>{e.command}</td>
                  <td>{e.exit_code ?? ''}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </Section>
  );
}

export function ShellTab() {
  return (
    <div className="flex flex-col gap-4">
      <CommandLogSection />
    </div>
  );
}
