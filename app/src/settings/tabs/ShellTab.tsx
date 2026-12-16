// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Shell tab: the workspace scope, the always-allowed and blocked commands,
 * and the command log (every shell command and every native delete or
 * program stop, secrets masked). Only this tab can change the lists.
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

export type ScopeChoice = 'folders' | 'computer';

export interface ShellSettings {
  scope: ScopeChoice;
  allow: { command: string; folder: string }[];
  deny: string[];
}

const EMPTY: ShellSettings = { scope: 'folders', allow: [], deny: [] };
const input = 'px-2 py-1 rounded-md text-xs flex-1 min-w-0';
const inputStyle = { background: 'rgb(var(--ph-rgb-fg) / 0.06)', color: 'var(--ph-color-text)' };
const hint = { color: 'var(--ph-color-text-secondary)' };

export function ShellSettingsSection() {
  const [settings, setSettings] = useState<ShellSettings>(EMPTY);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [command, setCommand] = useState('');
  const [folder, setFolder] = useState('');
  const [pattern, setPattern] = useState('');

  useEffect(() => {
    let live = true;
    invoke<ShellSettings>('get_shell_settings')
      .then((s) => {
        if (live && s) setSettings({ ...EMPTY, ...s });
      })
      .catch(() => undefined)
      .finally(() => {
        if (live) setLoaded(true);
      });
    return () => {
      live = false;
    };
  }, []);

  async function save(next: ShellSettings): Promise<boolean> {
    try {
      const saved = await invoke<ShellSettings>('set_shell_settings', { settings: next });
      setSettings(saved ? { ...EMPTY, ...saved } : next);
      setError(null);
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  async function addAllow() {
    if (!command.trim() || !folder.trim()) return;
    const ok = await save({ ...settings, allow: [...settings.allow, { command: command.trim(), folder: folder.trim() }] });
    if (ok) {
      setCommand('');
      setFolder('');
    }
  }

  async function addDeny() {
    if (!pattern.trim()) return;
    if (await save({ ...settings, deny: [...settings.deny, pattern.trim()] })) setPattern('');
  }

  return (
    <>
      <Section heading="Workspace">
        <div className="flex flex-col gap-2" role="radiogroup" aria-label="Workspace">
          <span className="text-xs" style={hint}>
            Where PointHand may create and change files without asking. Writing or deleting outside it always asks first; system folders and private data such as .ssh keep their own rules.
          </span>
          {(
            [
              ['folders', 'Only my PointHand folders'],
              ['computer', 'Whole computer'],
            ] as const
          ).map(([value, label]) => (
            <label key={value} className="flex items-center gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
              <input
                type="radio"
                name="shell-scope"
                checked={settings.scope === value}
                disabled={!loaded}
                onChange={() => void save({ ...settings, scope: value })}
              />
              {label}
            </label>
          ))}
        </div>
      </Section>
      <Section heading="Always allowed commands">
        <div className="flex flex-col gap-2">
          <span className="text-xs" style={hint}>
            Exact commands that run without asking, each only in its folder. Blocked commands always win.
          </span>
          {settings.allow.length === 0 ? (
            <span className="text-xs" style={hint}>None.</span>
          ) : (
            <ul className="flex flex-col gap-1">
              {settings.allow.map((a, i) => (
                <li key={a.command + '|' + a.folder} className="flex items-center gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
                  <span className="font-mono break-all flex-1">{a.command}</span>
                  <span className="break-all" style={hint}>{a.folder}</span>
                  <button
                    type="button"
                    className={btn}
                    style={btnStyle}
                    aria-label={'Remove ' + a.command}
                    onClick={() => void save({ ...settings, allow: settings.allow.filter((_, j) => j !== i) })}
                  >
                    Remove
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className="flex gap-2">
            <input className={input} style={inputStyle} placeholder="npm test" aria-label="Command" value={command} onChange={(e) => setCommand(e.target.value)} />
            <input className={input} style={inputStyle} placeholder="C:\Users\me\project" aria-label="Folder" value={folder} onChange={(e) => setFolder(e.target.value)} />
            <button type="button" className={btn} style={btnStyle} disabled={!loaded} onClick={() => void addAllow()}>Allow</button>
          </div>
        </div>
      </Section>
      <Section heading="Blocked commands">
        <div className="flex flex-col gap-2">
          <span className="text-xs" style={hint}>
            Commands PointHand always refuses. Use * for any text, for example git push*.
          </span>
          {settings.deny.length === 0 ? (
            <span className="text-xs" style={hint}>None.</span>
          ) : (
            <ul className="flex flex-col gap-1">
              {settings.deny.map((p, i) => (
                <li key={p} className="flex items-center gap-2 text-xs" style={{ color: 'var(--ph-color-text)' }}>
                  <span className="font-mono break-all flex-1">{p}</span>
                  <button
                    type="button"
                    className={btn}
                    style={btnStyle}
                    aria-label={'Remove ' + p}
                    onClick={() => void save({ ...settings, deny: settings.deny.filter((_, j) => j !== i) })}
                  >
                    Remove
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className="flex gap-2">
            <input className={input} style={inputStyle} placeholder="git push*" aria-label="Pattern" value={pattern} onChange={(e) => setPattern(e.target.value)} />
            <button type="button" className={btn} style={btnStyle} disabled={!loaded} onClick={() => void addDeny()}>Block</button>
          </div>
          {error ? <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>{error}</span> : null}
        </div>
      </Section>
    </>
  );
}

export function ShellTab() {
  return (
    <div className="flex flex-col gap-4">
      <ShellSettingsSection />
      <CommandLogSection />
    </div>
  );
}
