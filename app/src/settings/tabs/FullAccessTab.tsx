// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Full access: the disclosure and consent screen (exact copy in
 * i18n fa.*), pairing with the add-on, and the on/off switch.
 * The checkbox is never pre-ticked and the primary button stays disabled
 * until it is ticked. "Not now" leaves everything else working.
 */

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { useI18n, type MessageKey } from '../../i18n';
import { Section, Toggle } from '../components';
import type { SettingsTabId } from '../types';

export interface FullAccessStatus {
  consented: boolean;
  copy_version: string;
  enabled: boolean;
  status: 'off' | 'connected' | 'pairing' | 'not_found' | 'error';
  addon_version: string | null;
  message: string | null;
  pairing_code: string | null;
  edition: 'store' | 'direct';
  download_url: string;
  winget: string;
  /** False while the add-on is not published yet. */
  addon_available?: boolean;
  running: number;
}

const btn = 'px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed';
const primary = { background: 'var(--ph-color-accent)', color: 'var(--ph-color-accent-text)' };
const plain = { background: 'rgb(var(--ph-rgb-fg) / 0.08)', color: 'var(--ph-color-text)' };
const textStyle = { color: 'var(--ph-color-text)' };
const helpStyle = { color: 'var(--ph-color-text-secondary)' };

const SECTIONS: [MessageKey, MessageKey][] = [
  ['fa.auto.heading', 'fa.auto.body'],
  ['fa.confirm.heading', 'fa.confirm.body'],
  ['fa.never.heading', 'fa.never.body'],
  ['fa.risks.heading', 'fa.risks.body'],
  ['fa.stop.heading', 'fa.stop.body'],
  ['fa.revoke.heading', 'fa.revoke.body'],
];

export function ConsentScreen({
  edition,
  onAccept,
  onNotNow,
  onCopy,
}: {
  edition: 'store' | 'direct';
  onAccept: () => void;
  onNotNow: () => void;
  onCopy: () => void;
}) {
  const { t } = useI18n();
  const [ticked, setTicked] = useState(false);
  return (
    <div className="flex flex-col gap-3" style={textStyle}>
      <h2 className="text-base font-semibold">{t('fa.title')}</h2>
      <p className="text-sm leading-relaxed">{t('fa.intro')}</p>
      <h3 className="text-sm font-semibold">{t('fa.can.heading')}</h3>
      <ul className="list-disc pl-5 text-sm leading-relaxed">
        {t('fa.can.items')
          .split('\n')
          .map((item) => (
            <li key={item}>{item}</li>
          ))}
      </ul>
      {SECTIONS.map(([h, b]) => (
        <div key={h} className="flex flex-col gap-1">
          <h3 className="text-sm font-semibold">{t(h)}</h3>
          <p className="text-sm leading-relaxed">{t(b)}</p>
        </div>
      ))}
      {edition === 'store' ? <p className="text-sm leading-relaxed">{t('fa.addon.note')}</p> : null}
      <label className="flex items-start gap-2 text-sm cursor-pointer">
        <input type="checkbox" checked={ticked} onChange={(e) => setTicked(e.target.checked)} className="mt-1" />
        <span>{t('fa.consent.checkbox')}</span>
      </label>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={btn} style={primary} disabled={!ticked} onClick={onAccept}>
          {edition === 'store' ? t('fa.button.primary.store') : t('fa.button.primary.direct')}
        </button>
        {edition === 'store' ? (
          <button type="button" className={btn} style={plain} disabled={!ticked} onClick={onCopy}>
            {t('fa.button.copy')}
          </button>
        ) : null}
        <button type="button" className={btn} style={plain} onClick={onNotNow}>
          {t('fa.button.secondary')}
        </button>
      </div>
    </div>
  );
}

export function PairingScreen({ code, onConnect, onCancel }: { code: string; onConnect: () => void; onCancel: () => void }) {
  const { t } = useI18n();
  return (
    <div className="flex flex-col gap-3" style={textStyle}>
      <h2 className="text-base font-semibold">{t('fa.pair.title')}</h2>
      <p className="text-sm leading-relaxed">{t('fa.pair.body')}</p>
      <p className="text-3xl font-mono tracking-[0.3em]" aria-live="polite" data-testid="fa-code">
        {code}
      </p>
      <div className="flex gap-2">
        <button type="button" className={btn} style={primary} onClick={onConnect}>
          {t('fa.pair.connect')}
        </button>
        <button type="button" className={btn} style={plain} onClick={onCancel}>
          {t('fa.pair.cancel')}
        </button>
      </div>
    </div>
  );
}

export function FullAccessTab({ onOpenTab }: { onOpenTab?: (tab: SettingsTabId) => void }) {
  const { t } = useI18n();
  const [status, setStatus] = useState<FullAccessStatus | null>(null);
  const [showConsent, setShowConsent] = useState(false);
  const [done, setDone] = useState(false);
  const [confirmOff, setConfirmOff] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const s = await invoke<FullAccessStatus>('fa_status');
      setStatus(s);
      return s;
    } catch (e) {
      setError(String(e));
      return null;
    }
  }, []);

  useEffect(() => {
    let alive = true;
    void invoke<FullAccessStatus>('fa_status')
      .then((s) => {
        if (!alive) return;
        setStatus(s);
        // First visit: the explanation comes before anything else.
        setShowConsent(!s.consented);
      })
      .catch((e: unknown) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, []);

  const run = useCallback(
    async (cmd: string) => {
      setError(null);
      try {
        await invoke(cmd);
      } catch (e) {
        setError(String(e));
      }
      await refresh();
    },
    [refresh],
  );

  async function accept() {
    setError(null);
    try {
      await invoke('fa_consent');
      if (status?.edition === 'store') await invoke('open_url', { url: status.download_url });
    } catch (e) {
      setError(String(e));
    }
    setShowConsent(false);
    await refresh();
  }

  async function copyWinget() {
    if (!status) return;
    try {
      await navigator.clipboard?.writeText(status.winget);
      setCopied(true);
    } catch {
      // clipboard unavailable
    }
  }

  async function confirmPair() {
    await run('fa_pair_confirm');
    setDone(true);
  }

  async function turnOff() {
    setConfirmOff(false);
    await run('fa_disable');
    setDone(false);
  }

  if (!status) {
    return error ? <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>{error}</span> : null;
  }

  // Nothing to install yet: say so plainly instead of offering a download
  // and a winget command that both lead nowhere. A paired add-on (a
  // developer build) keeps the full screen.
  if (status.addon_available === false && !(status.enabled && status.consented) && status.status !== 'connected') {
    return (
      <div className="flex flex-col gap-4" style={textStyle}>
        <Section heading={t('fa.title')}>
          <p className="text-sm leading-relaxed" data-testid="fa-unavailable">
            {t('fa.unavailable')}
          </p>
        </Section>
      </div>
    );
  }

  if (showConsent) {
    return (
      <ConsentScreen
        edition={status.edition}
        onAccept={() => void accept()}
        onNotNow={() => setShowConsent(false)}
        onCopy={() => void copyWinget()}
      />
    );
  }

  if (status.status === 'pairing' && status.pairing_code) {
    return <PairingScreen code={status.pairing_code} onConnect={() => void confirmPair()} onCancel={() => void run('fa_pair_cancel')} />;
  }

  const on = status.enabled && status.consented;
  const stateWord =
    status.status === 'connected'
      ? t('fa.status.connected')
      : status.status === 'not_found'
        ? t('fa.status.not_found')
        : status.status === 'off'
          ? t('fa.status.off')
          : (status.message ?? status.status);

  return (
    <div className="flex flex-col gap-4" style={textStyle}>
      <Section heading={t('fa.title')}>
        <div className="flex flex-col gap-3">
          {done && status.status === 'connected' ? <p role="status" className="text-sm">{t('fa.pair.done')}</p> : null}
          <div className="flex items-center justify-between gap-3">
            <div className="flex flex-col">
              <span className="text-sm">{t('fa.settings.toggle')}</span>
              <span className="text-xs" style={helpStyle}>
                {t('fa.settings.toggle.help')}
              </span>
            </div>
            <Toggle
              checked={on}
              ariaLabel={t('fa.settings.toggle')}
              onChange={(next) => {
                if (next) setShowConsent(true);
                else if (status.running > 0) setConfirmOff(true);
                else void turnOff();
              }}
            />
          </div>
          {confirmOff ? (
            <div role="alert" className="flex flex-col gap-2 text-sm">
              <span>{t('fa.extra.running', { n: status.running })}</span>
              <div className="flex gap-2">
                <button type="button" className={btn} style={primary} onClick={() => void turnOff()}>
                  {t('fa.extra.stopAndOff')}
                </button>
                <button type="button" className={btn} style={plain} onClick={() => setConfirmOff(false)}>
                  {t('fa.extra.keepOn')}
                </button>
              </div>
            </div>
          ) : null}
          <span className="text-sm" data-testid="fa-status">
            {t('fa.settings.status', { state: on ? stateWord : t('fa.status.off'), version: status.addon_version ?? '—' })}
          </span>
          <span className="text-sm">{t('fa.settings.scope', { scope: t('fa.scope.folders') })}</span>
          {on && status.status === 'not_found' ? (
            <div className="flex flex-wrap gap-2">
              <button type="button" className={btn} style={plain} onClick={() => void invoke('open_url', { url: status.download_url })}>
                {t('fa.button.primary.store')}
              </button>
              <button type="button" className={btn} style={plain} onClick={() => void copyWinget()}>
                {copied ? t('fa.extra.copied') : t('fa.button.copy')}
              </button>
              <button type="button" className={btn} style={plain} onClick={() => void run('fa_connect')}>
                {t('fa.extra.connect')}
              </button>
            </div>
          ) : null}
          {on && status.status === 'error' ? (
            <div className="flex flex-wrap gap-2">
              <button type="button" className={btn} style={plain} onClick={() => void run('fa_connect')}>
                {t('fa.extra.connect')}
              </button>
              <button type="button" className={btn} style={plain} onClick={() => void run('fa_pair_start')}>
                {t('fa.extra.pairAgain')}
              </button>
            </div>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <button type="button" className={btn} style={plain} onClick={() => onOpenTab?.('shell')}>
              {t('fa.settings.history')}
            </button>
            <button type="button" className={btn} style={plain} onClick={() => onOpenTab?.('shell')}>
              {t('fa.settings.rules')}
            </button>
            {status.status === 'connected' ? (
              <button type="button" className={btn} style={plain} onClick={() => void run('fa_unpair')}>
                {t('fa.settings.unpair')}
              </button>
            ) : null}
          </div>
          <span className="text-xs" style={helpStyle}>
            {t('fa.settings.uninstall.help')}
          </span>
          {error ? (
            <span role="alert" className="text-xs" style={{ color: 'var(--ph-color-danger)' }}>
              {error}
            </span>
          ) : null}
        </div>
      </Section>
    </div>
  );
}
