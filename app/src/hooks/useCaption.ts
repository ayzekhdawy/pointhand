// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * The live action caption ("Clicking "Send""), shown for a moment after each
 * action the agent takes, in the UI language. The app never puts typed text
 * in a caption.
 */

import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useI18n, type MessageKey } from '../i18n';
import { en } from '../i18n/en';

export const CAPTION_EVENT = 'pointhand://caption';
export const CAPTION_MS = 2500;
const MAX_CAPTION = 120;

interface CaptionPayload {
  text: string;
  key: MessageKey | null;
  vars: Record<string, string>;
}

function isCaptionKey(key: unknown): key is MessageKey {
  return typeof key === 'string' && key.startsWith('caption.') && key in en;
}

export function parseCaption(payload: unknown): CaptionPayload | null {
  if (!payload || typeof payload !== 'object') return null;
  const p = payload as { text?: unknown; key?: unknown; vars?: unknown };
  const text = typeof p.text === 'string' ? p.text.slice(0, MAX_CAPTION) : '';
  if (!text) return null;
  const vars: Record<string, string> = {};
  if (p.vars && typeof p.vars === 'object') {
    for (const [k, v] of Object.entries(p.vars as Record<string, unknown>)) {
      if (typeof v === 'string') vars[k] = v.slice(0, MAX_CAPTION);
    }
  }
  return { text, key: isCaptionKey(p.key) ? p.key : null, vars };
}

export function useCaption(): string | null {
  const { t } = useI18n();
  const [caption, setCaption] = useState<CaptionPayload | null>(null);
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let unlisten: (() => void) | undefined;
    Promise.resolve()
      .then(() =>
        listen<unknown>(CAPTION_EVENT, (e) => {
          const c = parseCaption(e.payload);
          if (!c) return;
          setCaption(c);
          clearTimeout(timer);
          timer = setTimeout(() => setCaption(null), CAPTION_MS);
        }),
      )
      .then((u) => {
        if (live) unlisten = u;
        else u?.();
      })
      .catch(() => undefined);
    return () => {
      live = false;
      clearTimeout(timer);
      unlisten?.();
    };
  }, []);
  if (!caption) return null;
  return caption.key ? t(caption.key, caption.vars).slice(0, MAX_CAPTION) : caption.text;
}
