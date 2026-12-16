// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Sound → Voice → Usage: audio minutes in and out, screen frames
 * and tokens for the current session and this month, the estimated cost from
 * the editable price table, and an optional monthly cap that ends cloud voice
 * sessions when reached.
 */

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import { Section } from '../components';

export const USAGE_EVENT = 'pointhand://voice-usage';

export interface Counters {
  audio_in_secs: number;
  audio_out_secs: number;
  frames: number;
  prompt_tokens: number;
  completion_tokens: number;
}

export interface UsageLine {
  provider: string;
  counters: Counters;
  cost: number | null;
}

export interface UsageSummary {
  session: UsageLine | null;
  month: string;
  rows: UsageLine[];
  month_total: number;
  cap: number;
  currency: string;
  taken: string;
  prices_path: string | null;
  prices_error: string | null;
}

const NAMES: Record<string, string> = {
  gemini_live: 'Gemini Live',
  openai_realtime: 'OpenAI Realtime',
  local: 'Local',
};

export function formatMinutes(secs: number): string {
  if (secs < 60) return Math.round(secs) + ' s';
  return (secs / 60).toFixed(1) + ' min';
}

export function formatMoney(n: number, currency: string): string {
  const digits = n > 0 && n < 0.1 ? 3 : 2;
  return n.toFixed(digits) + ' ' + currency;
}

function describe(c: Counters): string {
  const parts = [formatMinutes(c.audio_in_secs) + ' in', formatMinutes(c.audio_out_secs) + ' out', c.frames + ' frames'];
  const tokens = c.prompt_tokens + c.completion_tokens;
  if (tokens) parts.push(tokens.toLocaleString('en-US') + ' tokens');
  return parts.join(' · ');
}

function Row({ label, line, currency }: { label: string; line: UsageLine; currency: string }) {
  return (
    <div className="flex items-baseline gap-2">
      <span className="font-medium">{label}</span>
      <span className="flex-1 min-w-0" style={{ color: 'var(--ph-color-text-secondary)' }}>
        {describe(line.counters)}
      </span>
      <span title="Estimate">{line.cost === null ? 'no price' : '≈ ' + formatMoney(line.cost, currency)}</span>
    </div>
  );
}

export function UsageSection() {
  const [summary, setSummary] = useState<UsageSummary | null>(null);
  const [cap, setCap] = useState('');
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const s = await Promise.resolve().then(() => invoke<UsageSummary>('usage_summary'));
      if (!s) return;
      setSummary(s);
      setCap(s.cap > 0 ? String(s.cap) : '');
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    void refresh();
    Promise.resolve()
      .then(() => listen(USAGE_EVENT, () => void refresh()))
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

  async function saveCap() {
    const n = cap.trim() === '' ? 0 : Number(cap.replace(',', '.'));
    if (!Number.isFinite(n) || n < 0) {
      setError('The cap must be a number (0 or empty for no cap).');
      return;
    }
    try {
      const saved = await invoke<number>('set_usage_cap', { monthlyCap: n });
      setError(null);
      setSummary((s) => (s ? { ...s, cap: typeof saved === 'number' ? saved : n } : s));
      setCap(typeof saved === 'number' && saved > 0 ? String(saved) : '');
    } catch (e) {
      setError(String(e));
    }
  }

  const currency = summary?.currency ?? 'USD';
  const reached = !!summary && summary.cap > 0 && summary.month_total >= summary.cap;
  return (
    <Section heading="Usage">
      <div className="flex flex-col gap-1 text-xs" aria-label="Voice usage">
        {summary === null && !error ? <span>Loading usage…</span> : null}
        {summary ? (
          <>
            {summary.session ? (
              <Row label="This session" line={summary.session} currency={currency} />
            ) : (
              <span>No voice session yet since PointHand started.</span>
            )}
            <span className="font-medium pt-1">This month ({summary.month})</span>
            {summary.rows.length ? (
              summary.rows.map((r) => (
                <Row key={r.provider} label={NAMES[r.provider] ?? r.provider} line={r} currency={currency} />
              ))
            ) : (
              <span>Nothing yet this month.</span>
            )}
            <span>
              Total this month (estimate): <strong>≈ {formatMoney(summary.month_total, currency)}</strong>
            </span>
            <label className="flex items-center gap-2 pt-1">
              <span>Monthly cap ({currency})</span>
              <input
                aria-label="Monthly cap"
                inputMode="decimal"
                placeholder="no cap"
                value={cap}
                onChange={(e) => setCap(e.target.value)}
                onBlur={() => void saveCap()}
                className="w-24 px-2 py-1 rounded-md border border-surface-border bg-transparent"
              />
            </label>
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              When this month&apos;s estimate reaches the cap, a cloud voice session ends and new ones do not start until
              next month or until you raise the cap. Local voice and dictation are free and never stopped.
            </span>
            {reached ? (
              <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
                The monthly cap is reached.
              </span>
            ) : null}
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              All costs are estimates: the prices in your table (defaults taken {summary.taken}) and the number of tokens
              counted for each screen frame are approximations. Your provider&apos;s bill is what counts.
            </span>
            {summary.prices_error ? (
              <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
                The price table has a mistake, so the defaults are used: {summary.prices_error}
              </span>
            ) : null}
            {summary.prices_path ? (
              <button
                type="button"
                className="self-start px-2 py-1 rounded-md cursor-pointer border border-surface-border"
                onClick={() => void invoke('reveal_price_table').catch((e) => setError(String(e)))}
              >
                Edit price table
              </button>
            ) : null}
          </>
        ) : null}
        {error ? (
          <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
            {error}
          </span>
        ) : null}
      </div>
    </Section>
  );
}
