// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Development-only frame meter (Ctrl+Shift+P). Shows frames per second and
 * the slowest frame in the last second, so jank is visible while working on
 * animations. Never shown in release builds.
 */

import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';

export interface FrameStats {
  fps: number;
  worstMs: number;
}

/** Summarises frame timestamps (ms) from the last second. */
export function summarizeFrames(stamps: number[]): FrameStats {
  if (stamps.length < 2) return { fps: 0, worstMs: 0 };
  let worst = 0;
  for (let i = 1; i < stamps.length; i++)
    worst = Math.max(worst, stamps[i] - stamps[i - 1]);
  const span = stamps[stamps.length - 1] - stamps[0];
  return {
    fps: span > 0 ? Math.round(((stamps.length - 1) * 1000) / span) : 0,
    worstMs: Math.round(worst),
  };
}

export function PerfOverlay() {
  const { t } = useI18n();
  const [stats, setStats] = useState<FrameStats>({ fps: 0, worstMs: 0 });
  useEffect(() => {
    let stamps: number[] = [];
    let id = 0;
    let last = 0;
    const tick = (now: number) => {
      stamps.push(now);
      stamps = stamps.filter((s) => now - s <= 1000);
      if (now - last >= 250) {
        last = now;
        setStats(summarizeFrames(stamps));
      }
      id = requestAnimationFrame(tick);
    };
    id = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(id);
  }, []);
  const slow = stats.worstMs > 32;
  return (
    <div
      role="status"
      aria-label={t('perf.aria')}
      className="fixed top-2 end-2 z-50 rounded-md px-2 py-1 font-mono text-xs bg-[rgb(var(--ph-rgb-surface-raised)/0.9)] text-text-primary pointer-events-none"
    >
      {stats.fps} fps ·{' '}
      <span className={slow ? 'text-[var(--ph-color-danger)]' : undefined}>
        {t('perf.worst', { ms: stats.worstMs })}
      </span>
    </div>
  );
}
