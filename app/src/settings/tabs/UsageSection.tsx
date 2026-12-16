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
import { useI18n } from '../../i18n';
import { currentT, type Translate } from '../translate';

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
};

export function formatMinutes(secs: number, t: Translate = currentT): string {
  if (secs < 60) return t('usage.secs', { n: Math.round(secs) });
  return t('usage.mins', { n: (secs / 60).toFixed(1) });
}

export function formatMoney(n: number, currency: string): string {
  const digits = n > 0 && n < 0.1 ? 3 : 2;
  return n.toFixed(digits) + ' ' + currency;
}

function describe(c: Counters, t: Translate): string {
  const parts = [
    t('usage.in', { time: formatMinutes(c.audio_in_secs, t) }),
    t('usage.out', { time: formatMinutes(c.audio_out_secs, t) }),
    t('usage.frames', { n: c.frames }),
  ];
  const tokens = c.prompt_tokens + c.completion_tokens;
  if (tokens) parts.push(t('usage.tokens', { n: tokens.toLocaleString('en-US') }));
  return parts.join(' · ');
}

function Row({ label, line, currency }: { label: string; line: UsageLine; currency: string }) {
  const { t } = useI18n();
  return (
    <div className="flex items-baseline gap-2">
      <span className="font-medium">{label}</span>
      <span className="flex-1 min-w-0" style={{ color: 'var(--ph-color-text-secondary)' }}>
        {describe(line.counters, t)}
      </span>
      <span title={t('usage.estimate')}>
        {line.cost === null ? t('usage.noPrice') : '≈ ' + formatMoney(line.cost, currency)}
      </span>
    </div>
  );
}

export function UsageSection() {
  const { t } = useI18n();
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
      setError(t('usage.capError'));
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
    <Section heading={t('usage.heading')}>
      <div className="flex flex-col gap-1 text-xs" aria-label={t('usage.aria')}>
        {summary === null && !error ? <span>{t('usage.loading')}</span> : null}
        {summary ? (
          <>
            {summary.session ? (
              <Row label={t('usage.session')} line={summary.session} currency={currency} />
            ) : (
              <span>{t('usage.noSession')}</span>
            )}
            <span className="font-medium pt-1">{t('usage.month', { month: summary.month })}</span>
            {summary.rows.length ? (
              summary.rows.map((r) => (
                <Row key={r.provider} label={r.provider === 'local' ? t('usage.local') : (NAMES[r.provider] ?? r.provider)} line={r} currency={currency} />
              ))
            ) : (
              <span>{t('usage.monthEmpty')}</span>
            )}
            <span>
              {t('usage.total')} <strong>≈ {formatMoney(summary.month_total, currency)}</strong>
            </span>
            <label className="flex items-center gap-2 pt-1">
              <span>{t('usage.capFor', { currency })}</span>
              <input
                aria-label={t('usage.cap')}
                inputMode="decimal"
                placeholder={t('usage.noCap')}
                value={cap}
                onChange={(e) => setCap(e.target.value)}
                onBlur={() => void saveCap()}
                className="w-24 px-2 py-1 rounded-md border border-surface-border bg-transparent"
              />
            </label>
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('usage.capHelp')}
            </span>
            {reached ? (
              <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
                {t('usage.capReached')}
              </span>
            ) : null}
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>
              {t('usage.estimates', { taken: summary.taken })}
            </span>
            {summary.prices_error ? (
              <span role="alert" style={{ color: 'var(--ph-color-danger)' }}>
                {t('usage.pricesError', { error: summary.prices_error })}
              </span>
            ) : null}
            {summary.prices_path ? (
              <button
                type="button"
                className="self-start px-2 py-1 rounded-md cursor-pointer border border-surface-border"
                onClick={() => void invoke('reveal_price_table').catch((e) => setError(String(e)))}
              >
                {t('usage.editPrices')}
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
