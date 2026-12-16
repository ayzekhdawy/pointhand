// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → About → Screen capture (Store build only). Shown once: asks
 * whether PointHand may capture a window without the yellow capture border
 * that Windows draws. Declining keeps the border; everything still works.
 */

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section } from '../components';
import { useI18n } from '../../i18n';

type Status = { store: boolean; asked: boolean };

export function BorderlessCaptureSection() {
  const { t } = useI18n();
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => invoke<Status>('borderless_capture_status'))
      .then((s) => {
        if (live && s?.store && !s.asked) setShow(true);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  async function answer(allow: boolean) {
    setBusy(true);
    try {
      const r = await invoke<string>('borderless_capture_answer', { allow });
      setResult(allow ? (r === 'allowed' ? 'allowed' : 'declined') : 'declined');
    } catch {
      setResult('declined');
    } finally {
      setBusy(false);
      setShow(false);
    }
  }

  if (!show && result === null) return null;

  const muted = { color: 'var(--ph-color-text-secondary)' };

  return (
    <Section heading={t('capture.heading')}>
      <div className="flex flex-col gap-2 text-xs">
        {show ? (
          <>
            <span>
              {t('capture.body')}
            </span>
            <div className="flex gap-2">
              <button type="button" disabled={busy} onClick={() => void answer(true)}>
                {t('capture.allow')}
              </button>
              <button type="button" disabled={busy} onClick={() => void answer(false)}>
                {t('capture.keep')}
              </button>
            </div>
          </>
        ) : (
          <span style={muted}>
            {result === 'allowed'
              ? t('capture.allowed')
              : t('capture.kept')}
          </span>
        )}
      </div>
    </Section>
  );
}
