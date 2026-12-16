// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Connect PointHand to AI tools (Settings → Integrations and the last
 * wizard step). Connect checks the bundled MCP server first, then uses the
 * tool's own command or edits its config file with a backup. Only entries
 * PointHand wrote are changed or removed.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

export interface IntegrationStatus {
  id: string;
  name: string;
  installed: boolean;
  connected: boolean;
  method: 'cli' | 'file' | 'copy';
  path?: string | null;
  docs: string;
  skill: boolean;
}

interface Connected {
  tools: number;
  backup?: string | null;
  restart_hint: string;
}

const muted = { color: 'var(--ph-color-text-secondary)' };
const box = { border: '1px solid rgb(var(--ph-rgb-fg) / 0.1)' };

export function methodText(s: IntegrationStatus): string {
  if (s.method === 'cli') return 'Uses its own command line tool.';
  if (s.method === 'file') return 'Adds PointHand to ' + (s.path ?? 'its config file') + ' (a backup is kept).';
  return 'Copy the config and paste it into its MCP settings.';
}

export function IntegrationsList({ compact = false }: { compact?: boolean }) {
  const [list, setList] = useState<IntegrationStatus[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [skill, setSkill] = useState<Record<string, boolean>>({});
  const [note, setNote] = useState<Record<string, { ok: boolean; text: string }>>({});

  const [round, setRound] = useState(0);
  const load = () => setRound((n) => n + 1);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<IntegrationStatus[]>('integrations_status'))
      .then((l) => {
        if (live) setList(Array.isArray(l) ? l : []);
      })
      .catch(() => {
        if (live) setList([]);
      });
    return () => {
      live = false;
    };
  }, [round]);

  function say(id: string, ok: boolean, text: string) {
    setNote((n) => ({ ...n, [id]: { ok, text } }));
  }

  async function connect(s: IntegrationStatus) {
    setBusy(s.id);
    try {
      const r = await invoke<Connected>('integration_connect', { id: s.id, skill: Boolean(skill[s.id]) });
      say(s.id, true, 'Connected: PointHand answered with ' + r.tools + ' tools. ' + r.restart_hint + (r.backup ? ' Backup: ' + r.backup : ''));
      load();
    } catch (e) {
      say(s.id, false, String(e));
    } finally {
      setBusy(null);
    }
  }

  async function disconnect(s: IntegrationStatus) {
    setBusy(s.id);
    try {
      await invoke('integration_disconnect', { id: s.id });
      say(s.id, true, 'Disconnected. ' + s.name + ' no longer starts PointHand.');
      load();
    } catch (e) {
      say(s.id, false, String(e));
    } finally {
      setBusy(null);
    }
  }

  async function copy(key: string, id: string) {
    try {
      const text = await invoke<string>('integration_snippet', { id });
      await navigator.clipboard.writeText(text);
      say(key, true, 'Config copied. Paste it into the MCP settings of your tool.');
    } catch (e) {
      say(key, false, String(e));
    }
  }

  if (list === null) return <div className="text-xs" style={muted}>Looking for your AI tools…</div>;

  const shown = compact ? list.filter((s) => s.installed || s.connected) : list;

  return (
    <div className="flex flex-col gap-2 text-xs">
      {shown.length === 0 ? <div style={muted}>No AI tools found on this PC. You can connect them later in Settings → Integrations.</div> : null}
      {shown.map((s) => (
        <div key={s.id} className="flex flex-col gap-1 rounded p-2" style={box}>
          <div className="flex items-center justify-between gap-2">
            <strong>{s.name}</strong>
            <span style={muted}>{s.connected ? 'Connected' : s.installed ? 'Not connected' : 'Not found'}</span>
          </div>
          {!compact ? <span style={muted}>{methodText(s)}</span> : null}
          {s.skill && !s.connected && s.method !== 'copy' ? (
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={Boolean(skill[s.id])}
                onChange={(e) => setSkill((k) => ({ ...k, [s.id]: e.target.checked }))}
                aria-label={'Also install the PointHand skill for ' + s.name}
              />
              Also install the PointHand skill (teaches it the look → act → check routine)
            </label>
          ) : null}
          <div className="flex gap-2">
            {s.method !== 'copy' ? (
              s.connected ? (
                <button type="button" disabled={busy !== null} onClick={() => void disconnect(s)} aria-label={'Disconnect ' + s.name}>
                  Disconnect
                </button>
              ) : (
                <button type="button" disabled={busy !== null} onClick={() => void connect(s)} aria-label={'Connect ' + s.name}>
                  {busy === s.id ? 'Checking…' : 'Connect'}
                </button>
              )
            ) : null}
            <button type="button" onClick={() => void copy(s.id, s.id)} aria-label={'Copy config for ' + s.name}>
              Copy config
            </button>
            {!compact ? (
              <button type="button" onClick={() => void invoke('open_url', { url: s.docs })} aria-label={'Help for ' + s.name}>
                Help
              </button>
            ) : null}
          </div>
          {note[s.id] ? (
            <span role={note[s.id].ok ? 'status' : 'alert'} style={{ color: note[s.id].ok ? 'inherit' : 'var(--ph-color-danger)' }}>
              {note[s.id].text}
            </span>
          ) : null}
        </div>
      ))}
      {!compact ? (
        <div className="flex flex-col gap-1 rounded p-2" style={box}>
          <strong>Other MCP clients</strong>
          <span style={muted}>Any tool that runs MCP servers over stdio can run PointHand.</span>
          <div>
            <button type="button" onClick={() => void copy('other', 'claude_desktop')} aria-label="Copy config for other clients">
              Copy config
            </button>
          </div>
          {note.other ? (
            <span role={note.other.ok ? 'status' : 'alert'}>{note.other.text}</span>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
