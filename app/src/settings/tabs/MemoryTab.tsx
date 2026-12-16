// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Memory: what PointHand remembers about the user. Proposals from
 * tasks or voice wait for the user's yes on a card; only confirmed memories
 * are used. Edit, delete, add, or reset everything. Conversation history is
 * separate and not touched here.
 */

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import { Section } from '../components';
import { type MessageKey, useI18n } from '../../i18n';

export const MEMORY_EVENT = 'pointhand://memory';
const MAX_TEXT = 300;

export interface MemoryRow {
  id: number;
  text: string;
  source: string;
  created_at: number;
  confirmed: boolean;
}

const SOURCE: Record<string, MessageKey> = {
  task: 'memory.source.task',
  voice: 'memory.source.voice',
  settings: 'memory.source.settings',
  import: 'memory.source.import',
};

function day(unix: number): string {
  return new Date(unix * 1000).toISOString().slice(0, 10);
}

export function MemoryTab() {
  const { t } = useI18n();
  const [rows, setRows] = useState<MemoryRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<{ id: number; text: string } | null>(null);
  const [draft, setDraft] = useState('');
  const [confirmReset, setConfirmReset] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const list = await Promise.resolve().then(() => invoke<MemoryRow[]>('memory_list'));
      setRows(Array.isArray(list) ? list : []);
    } catch (e) {
      setError(String(e));
      setRows([]);
    }
  }, []);

  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    void refresh();
    Promise.resolve()
      .then(() => listen(MEMORY_EVENT, () => void refresh()))
      .then((u) => {
        if (live) unlisten = u;
        else u?.();
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, [refresh]);

  async function run(cmd: string, args?: Record<string, unknown>) {
    setError(null);
    try {
      await invoke(cmd, args);
      await refresh();
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  const confirmed = (rows ?? []).filter((r) => r.confirmed);
  const waiting = (rows ?? []).filter((r) => !r.confirmed);

  return (
    <div className="flex flex-col gap-4">
      <Section heading={t('memory.heading')}>
        <div className="flex flex-col gap-2 text-xs">
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>
            {t('memory.intro')}
          </span>
          {rows === null ? <span>{t('memory.loading')}</span> : null}
          {rows !== null && confirmed.length === 0 ? <span>{t('memory.none')}</span> : null}
          <ul aria-label={t('memory.list')} className="flex flex-col gap-1">
            {confirmed.map((m) => (
              <li key={m.id} className="flex items-center gap-2">
                {editing?.id === m.id ? (
                  <>
                    <input
                      aria-label={t('memory.editAria')}
                      value={editing.text}
                      maxLength={MAX_TEXT}
                      onChange={(e) => setEditing({ id: m.id, text: e.target.value })}
                      className="flex-1 px-2 py-1 rounded-md border border-surface-border bg-transparent"
                    />
                    <button
                      type="button"
                      className="cursor-pointer"
                      onClick={() =>
                        void run('memory_update', { id: m.id, text: editing.text }).then((ok) => ok && setEditing(null))
                      }
                    >
                      {t('memory.save')}
                    </button>
                    <button type="button" className="cursor-pointer" onClick={() => setEditing(null)}>
                      {t('settings.cancel')}
                    </button>
                  </>
                ) : (
                  <>
                    <span className="flex-1 min-w-0">
                      {m.text}{' '}
                      <span style={{ color: 'var(--ph-color-text-secondary)' }}>
                        · {day(m.created_at)} · {SOURCE[m.source] ? t(SOURCE[m.source]) : m.source}
                      </span>
                    </span>
                    <button
                      type="button"
                      aria-label={t('memory.editName', { text: m.text })}
                      className="cursor-pointer"
                      onClick={() => setEditing({ id: m.id, text: m.text })}
                    >
                      {t('memory.edit')}
                    </button>
                    <button
                      type="button"
                      aria-label={t('memory.deleteName', { text: m.text })}
                      className="cursor-pointer"
                      onClick={() => void run('memory_delete', { id: m.id })}
                    >
                      {t('memory.delete')}
                    </button>
                  </>
                )}
              </li>
            ))}
          </ul>
          {waiting.length > 0 ? (
            <span role="status" style={{ color: 'var(--ph-color-text-secondary)' }}>
              {waiting.length === 1
                ? t('memory.waitingOne')
                : t('memory.waitingMany', { n: waiting.length })}
            </span>
          ) : null}
          <div className="flex items-center gap-2">
            <input
              aria-label={t('memory.new')}
              placeholder={t('memory.placeholder')}
              value={draft}
              maxLength={MAX_TEXT}
              onChange={(e) => setDraft(e.target.value)}
              className="flex-1 px-2 py-1 rounded-md border border-surface-border bg-transparent"
            />
            <button
              type="button"
              disabled={!draft.trim()}
              className="px-2 py-1 rounded-md cursor-pointer border border-surface-border"
              onClick={() => void run('memory_add', { text: draft }).then((ok) => ok && setDraft(''))}
            >
              {t('memory.add')}
            </button>
          </div>
          {error ? (
            <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
              {error}
            </span>
          ) : null}
        </div>
      </Section>
      <Section heading={t('memory.resetHeading')}>
        <div className="flex flex-col gap-2 text-xs">
          {confirmReset ? (
            <div role="alertdialog" aria-label={t('memory.reset')} className="flex items-center gap-2">
              <span className="flex-1">{t('memory.resetQuestion')}</span>
              <button type="button" className="cursor-pointer" onClick={() => setConfirmReset(false)}>
                {t('settings.cancel')}
              </button>
              <button
                type="button"
                className="px-2 py-1 rounded-md cursor-pointer"
                style={{ color: 'var(--ph-color-danger)' }}
                onClick={() => void run('memory_reset').then(() => setConfirmReset(false))}
              >
                {t('memory.deleteAll')}
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="self-start px-2 py-1 rounded-md cursor-pointer border border-surface-border"
              onClick={() => setConfirmReset(true)}
            >
              {t('memory.reset')}
            </button>
          )}
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>{t('memory.historySeparate')}</span>
        </div>
      </Section>
    </div>
  );
}
