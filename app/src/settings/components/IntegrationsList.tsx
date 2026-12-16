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
import { useI18n } from '../../i18n';
import { currentT, type Translate } from '../translate';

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

export function methodText(s: IntegrationStatus, t: Translate = currentT): string {
  if (s.method === 'cli') return t('integrations.method.cli');
  if (s.method === 'file')
    return t('integrations.method.file', { path: s.path ?? t('integrations.method.fileFallback') });
  return t('integrations.method.copy');
}

export function IntegrationsList({ compact = false }: { compact?: boolean }) {
  const { t } = useI18n();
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
      say(
        s.id,
        true,
        t('integrations.connected', { n: r.tools }) +
          ' ' +
          r.restart_hint +
          (r.backup ? ' ' + t('integrations.backup', { path: r.backup }) : ''),
      );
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
      say(s.id, true, t('integrations.disconnected', { name: s.name }));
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
      say(key, true, t('integrations.copied'));
    } catch (e) {
      say(key, false, String(e));
    }
  }

  if (list === null) return <div className="text-xs" style={muted}>{t('integrations.looking')}</div>;

  const shown = compact ? list.filter((s) => s.installed || s.connected) : list;

  return (
    <div className="flex flex-col gap-2 text-xs">
      {shown.length === 0 ? <div style={muted}>{t('integrations.none')}</div> : null}
      {shown.map((s) => (
        <div key={s.id} className="flex flex-col gap-1 rounded p-2" style={box}>
          <div className="flex items-center justify-between gap-2">
            <strong>{s.name}</strong>
            <span style={muted}>{s.connected
                ? t('integrations.status.connected')
                : s.installed
                  ? t('integrations.status.notConnected')
                  : t('integrations.status.notFound')}</span>
          </div>
          {!compact ? <span style={muted}>{methodText(s, t)}</span> : null}
          {s.skill && !s.connected && s.method !== 'copy' ? (
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={Boolean(skill[s.id])}
                onChange={(e) => setSkill((k) => ({ ...k, [s.id]: e.target.checked }))}
                aria-label={t('integrations.skillFor', { name: s.name })}
              />
              {t('integrations.skill')}
            </label>
          ) : null}
          <div className="flex gap-2">
            {s.method !== 'copy' ? (
              s.connected ? (
                <button type="button" disabled={busy !== null} onClick={() => void disconnect(s)} aria-label={t('integrations.disconnectName', { name: s.name })}>
                  {t('integrations.disconnect')}
                </button>
              ) : (
                <button type="button" disabled={busy !== null} onClick={() => void connect(s)} aria-label={t('integrations.connectName', { name: s.name })}>
                  {busy === s.id ? t('integrations.checking') : t('integrations.connect')}
                </button>
              )
            ) : null}
            <button type="button" onClick={() => void copy(s.id, s.id)} aria-label={t('integrations.copyFor', { name: s.name })}>
              {t('integrations.copy')}
            </button>
            {!compact ? (
              <button type="button" onClick={() => void invoke('open_url', { url: s.docs })} aria-label={t('integrations.helpFor', { name: s.name })}>
                {t('integrations.help')}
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
          <strong>{t('integrations.other')}</strong>
          <span style={muted}>{t('integrations.otherHelp')}</span>
          <div>
            <button type="button" onClick={() => void copy('other', 'claude_desktop')} aria-label={t('integrations.copyOther')}>
              {t('integrations.copy')}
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
