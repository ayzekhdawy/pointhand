// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Phones: adb status (and Google's platform-tools download after
 * the user accepts Google's terms; not in the Store edition), connected
 * phones, Wireless debugging pairing, a read-only live view, apps PointHand
 * must not touch on the phone, and whether the user's own Manina is installed.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { useI18n } from '../../i18n';
import { Section } from '../components';

export interface PhoneDevice {
  serial: string;
  name: string;
  state: string;
  ready: boolean;
  wireless: boolean;
}

export interface PhoneStatus {
  adb: string | null;
  own_copy: boolean;
  devices: PhoneDevice[];
  error: string | null;
  manina: string | null;
  blocked_packages: string[];
  can_download: boolean;
  platform_tools_url: string;
  platform_tools_terms: string;
}

interface Frame {
  png_base64: string;
  width: number;
  height: number;
}

const btn =
  'px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed';
const primary = {
  background: 'var(--ph-color-accent)',
  color: 'var(--ph-color-accent-text)',
};
const plain = {
  background: 'rgb(var(--ph-rgb-fg) / 0.08)',
  color: 'var(--ph-color-text)',
};
const textStyle = { color: 'var(--ph-color-text)' };
const helpStyle = { color: 'var(--ph-color-text-secondary)' };
const input = 'px-2 py-1 rounded-md text-xs';
const inputStyle = {
  background: 'rgb(var(--ph-rgb-fg) / 0.06)',
  color: 'var(--ph-color-text)',
  border: '1px solid rgb(var(--ph-rgb-fg) / 0.15)',
};

export const VIEW_INTERVAL_MS = 700;

export function PhonesTab() {
  const { t } = useI18n();
  const [status, setStatus] = useState<PhoneStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [accepted, setAccepted] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [pairAddr, setPairAddr] = useState('');
  const [pairCode, setPairCode] = useState('');
  const [connectAddr, setConnectAddr] = useState('');
  const [blocked, setBlocked] = useState('');
  const [viewing, setViewing] = useState<string | null>(null);
  const [frame, setFrame] = useState<Frame | null>(null);
  const busyRef = useRef(false);

  const refresh = useCallback(async () => {
    try {
      const s = await invoke<PhoneStatus>('phone_status');
      setStatus(s);
      setBlocked(s.blocked_packages.join('\n'));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (!viewing) return;
    let alive = true;
    const tick = async () => {
      if (busyRef.current) return;
      busyRef.current = true;
      try {
        const f = await invoke<Frame>('phone_view_frame', { serial: viewing });
        if (alive) setFrame(f);
      } catch (e) {
        if (alive) {
          setError(String(e));
          setViewing(null);
        }
      } finally {
        busyRef.current = false;
      }
    };
    void tick();
    const id = window.setInterval(() => void tick(), VIEW_INTERVAL_MS);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [viewing]);

  const run = async (f: () => Promise<unknown>, done?: string) => {
    setError(null);
    setNote(null);
    try {
      const out = await f();
      setNote(done ?? (typeof out === 'string' ? out : null));
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  };

  const download = async () => {
    setDownloading(true);
    await run(() =>
      invoke('phone_download_platform_tools', { acceptedTerms: accepted }),
    );
    setDownloading(false);
  };

  const deviceState = (d: PhoneDevice) =>
    d.ready
      ? t('phones.devices.ready')
      : d.state === 'unauthorized'
        ? t('phones.devices.unauthorized')
        : d.state === 'offline'
          ? t('phones.devices.offline')
          : d.state;

  return (
    <div className="flex flex-col gap-3" style={textStyle}>
      <p className="text-sm leading-relaxed" style={helpStyle}>
        {t('phones.intro')}
      </p>
      {error ? (
        <p
          role="alert"
          className="text-xs"
          style={{ color: 'var(--ph-color-danger)' }}
        >
          {error}
        </p>
      ) : null}
      {note ? (
        <p role="status" className="text-xs" style={helpStyle}>
          {note}
        </p>
      ) : null}

      <Section heading={t('phones.adb.heading')}>
        {status?.adb ? (
          <p className="text-xs" style={helpStyle}>
            {t('phones.adb.found', { path: status.adb })}
            {status.own_copy ? ` (${t('phones.adb.own')})` : ''}
          </p>
        ) : status ? (
          <div className="flex flex-col gap-2">
            <p className="text-sm">{t('phones.adb.missing')}</p>
            {status.can_download ? (
              <>
                <p className="text-xs" style={helpStyle}>
                  {t('phones.adb.terms')}{' '}
                  <a
                    href={status.platform_tools_terms}
                    target="_blank"
                    rel="noreferrer"
                  >
                    {status.platform_tools_terms}
                  </a>
                </p>
                <label className="flex items-start gap-2 text-xs cursor-pointer">
                  <input
                    type="checkbox"
                    checked={accepted}
                    onChange={(e) => setAccepted(e.target.checked)}
                    className="mt-0.5"
                  />
                  <span>{t('phones.adb.accept')}</span>
                </label>
                <div>
                  <button
                    type="button"
                    className={btn}
                    style={primary}
                    disabled={!accepted || downloading}
                    onClick={() => void download()}
                  >
                    {downloading
                      ? t('phones.adb.downloading')
                      : t('phones.adb.download')}
                  </button>
                </div>
              </>
            ) : (
              <p className="text-xs" style={helpStyle}>
                {t('phones.adb.store')}
              </p>
            )}
          </div>
        ) : null}
      </Section>

      <Section heading={t('phones.devices.heading')}>
        <div className="flex flex-col gap-2">
          {status && status.devices.length === 0 ? (
            <p className="text-xs" style={helpStyle}>
              {status.error ?? t('phones.devices.none')}
            </p>
          ) : null}
          <ul className="flex flex-col gap-1">
            {status?.devices.map((d) => (
              <li
                key={d.serial}
                className="flex items-center justify-between gap-2 text-sm"
              >
                <span>
                  {d.name}{' '}
                  <span style={helpStyle}>
                    ({d.serial}
                    {d.wireless ? `, ${t('phones.devices.wifi')}` : ''})
                  </span>
                </span>
                <span className="flex items-center gap-2">
                  <span className="text-xs" style={helpStyle}>
                    {deviceState(d)}
                  </span>
                  {d.ready ? (
                    <button
                      type="button"
                      className={btn}
                      style={plain}
                      onClick={() => {
                        setFrame(null);
                        setViewing(viewing === d.serial ? null : d.serial);
                      }}
                    >
                      {viewing === d.serial
                        ? t('phones.view.stop')
                        : t('phones.view.start')}
                    </button>
                  ) : null}
                </span>
              </li>
            ))}
          </ul>
          <div>
            <button
              type="button"
              className={btn}
              style={plain}
              onClick={() => void refresh()}
            >
              {t('phones.devices.refresh')}
            </button>
          </div>
        </div>
      </Section>

      {viewing && frame ? (
        <Section heading={t('phones.view.heading')}>
          <img
            src={`data:image/png;base64,${frame.png_base64}`}
            alt={t('phones.view.alt', {
              name:
                status?.devices.find((d) => d.serial === viewing)?.name ??
                viewing,
            })}
            style={{
              maxHeight: 420,
              width: 'auto',
              aspectRatio: `${frame.width} / ${frame.height}`,
              borderRadius: 12,
            }}
          />
        </Section>
      ) : null}

      <Section heading={t('phones.pair.heading')}>
        <div className="flex flex-col gap-2">
          <p className="text-xs" style={helpStyle}>
            {t('phones.pair.help')}
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <input
              aria-label={t('phones.pair.address')}
              placeholder="192.168.1.20:37099"
              className={input}
              style={inputStyle}
              value={pairAddr}
              onChange={(e) => setPairAddr(e.target.value)}
            />
            <input
              aria-label={t('phones.pair.code')}
              placeholder="123456"
              inputMode="numeric"
              maxLength={6}
              className={input}
              style={inputStyle}
              value={pairCode}
              onChange={(e) => setPairCode(e.target.value)}
            />
            <button
              type="button"
              className={btn}
              style={plain}
              disabled={!pairAddr || pairCode.length !== 6}
              onClick={() =>
                void run(() =>
                  invoke('phone_pair', { hostPort: pairAddr, code: pairCode }),
                )
              }
            >
              {t('phones.pair.button')}
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <input
              aria-label={t('phones.pair.connectAddress')}
              placeholder="192.168.1.20:41234"
              className={input}
              style={inputStyle}
              value={connectAddr}
              onChange={(e) => setConnectAddr(e.target.value)}
            />
            <button
              type="button"
              className={btn}
              style={plain}
              disabled={!connectAddr}
              onClick={() =>
                void run(() =>
                  invoke('phone_connect', { hostPort: connectAddr }),
                )
              }
            >
              {t('phones.pair.connect')}
            </button>
          </div>
        </div>
      </Section>

      <Section heading={t('phones.blocked.heading')}>
        <div className="flex flex-col gap-2">
          <p className="text-xs" style={helpStyle}>
            {t('phones.blocked.help')}
          </p>
          <textarea
            aria-label={t('phones.blocked.heading')}
            rows={3}
            className={input}
            style={inputStyle}
            value={blocked}
            onChange={(e) => setBlocked(e.target.value)}
          />
          <div>
            <button
              type="button"
              className={btn}
              style={plain}
              onClick={() =>
                void run(
                  () =>
                    invoke('set_phone_blocked_packages', {
                      packages: blocked
                        .split('\n')
                        .map((s) => s.trim())
                        .filter(Boolean),
                    }),
                  t('phones.blocked.saved'),
                )
              }
            >
              {t('phones.blocked.save')}
            </button>
          </div>
        </div>
      </Section>

      <Section heading={t('phones.manina.heading')}>
        <p className="text-xs" style={helpStyle}>
          {status?.manina
            ? t('phones.manina.found', { path: status.manina })
            : t('phones.manina.missing')}
        </p>
      </Section>
    </div>
  );
}
