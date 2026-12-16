// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Local-model download helper for Ollama models: shows each model's download
 * size and the free space where Ollama keeps models before anything is
 * pulled, then pulls through the local Ollama with progress. Nothing
 * downloads until the user presses Download.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useI18n } from '../../i18n';

export const OLLAMA_EVENT = 'pointhand://ollama-pull';

export interface OllamaModelInfo {
  name: string;
  installed: boolean | null;
  size: number | null;
  free: number | null;
  needs: number | null;
}

export function formatBytes(bytes: number): string {
  return bytes >= 1e9 ? (bytes / 1e9).toFixed(1) + ' GB' : Math.max(1, Math.round(bytes / 1e6)) + ' MB';
}

/** True when the disk is known to be too full for the model. */
export function tooBig(info: OllamaModelInfo): boolean {
  return info.needs != null && info.free != null && info.needs > info.free;
}

async function fetchInfos(list: string[]): Promise<Record<string, OllamaModelInfo>> {
  const got = await Promise.all(
    list.map((name) =>
      Promise.resolve()
        .then(() => invoke<OllamaModelInfo>('ollama_model_info', { name }))
        .catch(() => null),
    ),
  );
  const out: Record<string, OllamaModelInfo> = {};
  got.forEach((g, i) => {
    if (g) out[list[i]] = g;
  });
  return out;
}

export function OllamaModels({ names }: { names: string[] }) {
  const { t } = useI18n();
  const wanted = names.map((n) => n.trim()).filter(Boolean);
  const key = wanted.join('|');
  const [infos, setInfos] = useState<Record<string, OllamaModelInfo>>({});
  const [progress, setProgress] = useState<Record<string, number>>({});
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    void fetchInfos(key ? key.split('|') : []).then((got) => {
      if (live) setInfos((old) => ({ ...old, ...got }));
    });
    return () => {
      live = false;
    };
  }, [key]);

  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    Promise.resolve()
      .then(() =>
        listen<{ event?: string; name?: string; done?: number; total?: number; message?: string }>(OLLAMA_EVENT, (e) => {
          const p = e.payload ?? {};
          const name = typeof p.name === 'string' ? p.name : '';
          if (!name) return;
          if (p.event === 'progress') {
            if (p.total) setProgress((old) => ({ ...old, [name]: Math.floor(((p.done ?? 0) * 100) / (p.total ?? 1)) }));
          } else if (p.event === 'done' || p.event === 'error') {
            setProgress((old) => {
              const next = { ...old };
              delete next[name];
              return next;
            });
            setFailed(p.event === 'error' ? String(p.message ?? '') : null);
            void fetchInfos([name]).then((got) => setInfos((old) => ({ ...old, ...got })));
          }
        }),
      )
      .then((u) => {
        if (live) unlisten = u;
        else u?.();
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, []);

  async function pull(name: string) {
    setFailed(null);
    setProgress((old) => ({ ...old, [name]: 0 }));
    try {
      await invoke('ollama_pull', { name });
    } catch (e) {
      setFailed(String(e));
      setProgress((old) => {
        const next = { ...old };
        delete next[name];
        return next;
      });
    }
  }

  if (!wanted.length) return null;
  return (
    <div className="flex flex-col gap-1" aria-label={t('ollama.models')}>
      {wanted.map((name) => {
        const info = infos[name];
        const size = info?.size != null ? formatBytes(info.size) : null;
        return (
          <div key={name} className="flex items-center gap-2">
            <span className="flex-1 min-w-0">
              <span className="font-medium">Ollama: {name}</span>{' '}
              <span style={{ color: 'var(--ph-color-text-secondary)' }}>
                {size ?? t('ollama.sizeUnknown')}
                {info?.free != null ? ' · ' + t('ollama.free', { size: formatBytes(info.free) }) : ''}
              </span>
            </span>
            {!info ? (
              <span role="status">{t('ollama.checking')}</span>
            ) : info.installed === null ? (
              <span role="status">{t('ollama.notRunning')}</span>
            ) : info.installed ? (
              <span role="status">{t('ollama.installed')}</span>
            ) : name in progress ? (
              <span role="status">{progress[name]}%</span>
            ) : tooBig(info) ? (
              <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
                {t('ollama.noSpace')}
              </span>
            ) : (
              <button
                type="button"
                className="px-2 py-1 rounded-md cursor-pointer bg-primary text-neutral"
                aria-label={t('ollama.downloadName', { name }) + (size ? ' (' + size + ')' : '')}
                onClick={() => void pull(name)}
              >
                {t('ollama.download')}{size ? ' ' + size : ''}
              </button>
            )}
          </div>
        );
      })}
      {Object.values(infos).some((i) => i.installed === null) ? (
        <span style={{ color: 'var(--ph-color-text-secondary)' }}>
          {t('ollama.install')}
        </span>
      ) : null}
      {failed !== null ? (
        <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
          {failed || t('ollama.failed')}
        </span>
      ) : null}
    </div>
  );
}
