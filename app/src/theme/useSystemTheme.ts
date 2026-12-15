// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Follows Windows: light/dark app mode (`prefers-color-scheme`), contrast
 * themes (`forced-colors`) and "Animation effects" (`prefers-reduced-motion`).
 * WebView2 reports all three and fires change events when Windows changes,
 * so the UI live-switches without a restart.
 */

import { useSyncExternalStore } from 'react';

export interface SystemAppearance {
  dark: boolean;
  highContrast: boolean;
  reducedMotion: boolean;
}

const QUERIES = {
  dark: '(prefers-color-scheme: dark)',
  highContrast: '(forced-colors: active)',
  reducedMotion: '(prefers-reduced-motion: reduce)',
} as const;

function query(q: string): MediaQueryList | null {
  return typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function'
    ? window.matchMedia(q)
    : null;
}

let cached: SystemAppearance | null = null;
let cachedKey = '';

export function readSystemAppearance(): SystemAppearance {
  // Without matchMedia (tests, very old shells) assume the PointHand default: dark.
  const dark = query(QUERIES.dark)?.matches ?? true;
  const highContrast = query(QUERIES.highContrast)?.matches ?? false;
  const reducedMotion = query(QUERIES.reducedMotion)?.matches ?? false;
  const key = [dark, highContrast, reducedMotion].join();
  if (!cached || key !== cachedKey) {
    cached = { dark, highContrast, reducedMotion };
    cachedKey = key;
  }
  return cached;
}

function subscribe(onChange: () => void): () => void {
  const lists = Object.values(QUERIES)
    .map(query)
    .filter((l): l is MediaQueryList => l !== null);
  for (const l of lists) l.addEventListener('change', onChange);
  return () => {
    for (const l of lists) l.removeEventListener('change', onChange);
  };
}

export function useSystemAppearance(): SystemAppearance {
  return useSyncExternalStore(
    subscribe,
    readSystemAppearance,
    readSystemAppearance,
  );
}
