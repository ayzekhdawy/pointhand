// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * The live action caption ("Clicking "Send""), shown for a moment after each
 * action the agent takes. The app never puts typed text in a caption.
 */

import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';

export const CAPTION_EVENT = 'pointhand://caption';
export const CAPTION_MS = 2500;

export function useCaption(): string | null {
  const [text, setText] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let unlisten: (() => void) | undefined;
    Promise.resolve()
      .then(() =>
        listen<{ text?: unknown }>(CAPTION_EVENT, (e) => {
          const t = typeof e.payload?.text === 'string' ? e.payload.text.slice(0, 120) : '';
          if (!t) return;
          setText(t);
          clearTimeout(timer);
          timer = setTimeout(() => setText(null), CAPTION_MS);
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
  return text;
}
