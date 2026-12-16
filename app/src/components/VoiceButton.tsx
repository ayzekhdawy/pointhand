// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Mic button and waveform for the ask bar. The first time, it shows which
 * provider is used and what is sent, and starts only after the user agrees.
 * The waveform is animated from the voice state; no audio reaches the UI.
 */

import { createContext, use, useState } from 'react';
import type { ReactElement } from 'react';
import { createPortal } from 'react-dom';
import { useI18n } from '../i18n';
import type { MessageKey } from '../i18n';
import type { DictationNotice, StartResult, VoiceMode, VoiceState, VoiceStatus } from '../hooks/useVoice';

type Notice = 'disclosure' | 'no_key' | 'not_installed' | 'models_missing' | 'usage_cap';

const ERROR_KEYS: Record<string, MessageKey> = {
  ollama_not_running: 'voice.error.ollama_not_running',
  ollama_model_missing: 'voice.error.ollama_model_missing',
  models_missing: 'voice.error.models_missing',
  ollama_url: 'voice.error.ollama_url',
  usage_cap: 'voice.error.usage_cap',
};

const DICTATION_KEYS: Record<DictationNotice, MessageKey> = {
  dictation_refused: 'voice.dictation.refused',
  dictation_declined: 'voice.dictation.declined',
  dictation_failed: 'voice.dictation.failed',
};

const NOTICE_KEYS: Record<Exclude<Notice, 'disclosure'>, MessageKey> = {
  no_key: 'voice.noKey',
  not_installed: 'voice.notInstalled',
  models_missing: 'voice.modelsMissing',
  usage_cap: 'voice.error.usage_cap',
};

interface VoiceButtonProps {
  status: VoiceStatus | null;
  state: VoiceState;
  start: () => Promise<StartResult>;
  stop: () => Promise<void>;
  acceptDisclosure: () => Promise<void>;
  /** Starts dictation (speech typed into the focused field). */
  dictate?: () => Promise<StartResult>;
  mode?: VoiceMode;
  dictationNotice?: DictationNotice | null;
}

const PEN_ICON = (
  <svg width="15" height="15" viewBox="0 0 20 20" fill="none" aria-hidden="true">
    <path d="M4 16l1-4 8-8 3 3-8 8-4 1z" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
    <path d="M11.5 5.5l3 3" stroke="currentColor" strokeWidth="1.6" />
  </svg>
);

const MIC_ICON = (
  <svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true">
    <rect x="7" y="2" width="6" height="10" rx="3" fill="currentColor" />
    <path d="M4.5 9.5a5.5 5.5 0 0011 0M10 15v3" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
  </svg>
);

export function Waveform({ active }: { active: boolean }) {
  return (
    <span aria-hidden="true" className="flex items-end gap-[2px] h-3" data-testid="voice-waveform">
      {[0, 1, 2, 3].map((i) => (
        <span
          key={i}
          className={active ? 'voice-bar voice-bar-active' : 'voice-bar'}
          style={{
            width: 2,
            height: active ? undefined : 3,
            background: 'var(--ph-color-primary, var(--ph-color-text))',
            animationDelay: active ? String(i * 120) + 'ms' : undefined,
          }}
        />
      ))}
    </span>
  );
}

/** The element in the ask bar that hosts voice notices (null: inline). */
export const VoiceNoticeSlotContext = createContext<HTMLElement | null>(null);

export function VoiceButton({
  status,
  state,
  start,
  stop,
  acceptDisclosure,
  dictate,
  mode = 'assistant',
  dictationNotice,
}: VoiceButtonProps) {
  const { t } = useI18n();
  const [notice, setNotice] = useState<Notice | null>(null);
  const on = state.state !== 'off' && state.state !== 'error';
  const dictating = on && mode === 'dictation';
  const active = state.state === 'listening' || state.state === 'acting';
  // The ask bar keeps a slot under its input row: a card shown there is part
  // of the bar, so the window grows to fit it instead of clipping it.
  const slot = use(VoiceNoticeSlotContext);

  async function toggle() {
    if (on) {
      await stop();
      return;
    }
    const r = await start();
    setNotice(r === 'started' || r === 'error' ? null : r);
  }

  async function startDictation() {
    if (!dictate) return;
    const r = await dictate();
    setNotice(r === 'started' || r === 'error' || r === 'disclosure' ? null : r);
  }

  async function agree() {
    await acceptDisclosure();
    setNotice(null);
    const r = await start();
    if (r !== 'started' && r !== 'error' && r !== 'disclosure') setNotice(r);
  }

  const provider = status?.provider_name || 'the voice provider';
  const errorKey = state.state === 'error' && state.code ? ERROR_KEYS[state.code] : undefined;
  const errorText =
    state.state === 'error'
      ? errorKey
        ? t(errorKey, { detail: state.message ?? '' })
        : state.message
      : dictationNotice
        ? t(DICTATION_KEYS[dictationNotice])
        : undefined;
  const stopLabel = dictating ? t('voice.dictation.stop') : t('voice.stop');
  return (
    <span className="relative shrink-0 flex items-center gap-1">
      <button
        type="button"
        onClick={() => void toggle()}
        aria-pressed={on}
        aria-label={on ? stopLabel : t('voice.start')}
        title={on ? stopLabel : t('voice.start')}
        className={'w-7 h-7 flex items-center justify-center rounded-lg transition-colors duration-150 cursor-pointer outline-none ' + (on ? 'text-[var(--ph-color-danger)]' : 'text-text-secondary hover:text-text-primary hover:bg-white/8')}
      >
        {dictating ? PEN_ICON : MIC_ICON}
      </button>
      {!on && dictate ? (
        <button
          type="button"
          onClick={() => void startDictation()}
          aria-label={t('voice.dictation.start')}
          title={t('voice.dictation.start')}
          className="w-7 h-7 flex items-center justify-center rounded-lg transition-colors duration-150 cursor-pointer outline-none text-text-secondary hover:text-text-primary hover:bg-white/8"
        >
          {PEN_ICON}
        </button>
      ) : null}
      {on ? <Waveform active={active} /> : null}
      {dictating ? (
        <span className="text-[11px]" style={{ color: 'var(--ph-color-text-secondary)' }}>
          {t('voice.dictation.on')}
        </span>
      ) : null}
      {errorText && !notice ? (
        <span role="alert" className="max-w-48 truncate text-[11px]" title={errorText} style={{ color: 'var(--ph-color-danger)' }}>
          {errorText}
        </span>
      ) : null}
      {notice && card(
        <div
          role="dialog"
          aria-label={t('voice.disclosure.title')}
          className={
            slot
              ? 'mx-3 mb-3 p-3 rounded-lg text-xs border border-surface-border bg-surface-elevated'
              : 'absolute bottom-full right-0 mb-2 w-72 p-3 rounded-lg text-xs z-50 border border-surface-border bg-surface-base'
          }
          style={{ color: 'var(--ph-color-text)' }}
        >
          {notice === 'disclosure' ? (
            <>
              <div className="font-medium mb-1">{t('voice.disclosure.title')}</div>
              <p style={{ color: 'var(--ph-color-text-secondary)' }}>
                {t('voice.disclosure.body', { provider })}
              </p>
              <div className="flex justify-end gap-2 mt-2">
                <button type="button" className="px-2 py-1 rounded-md cursor-pointer" onClick={() => setNotice(null)}>
                  {t('voice.disclosure.cancel')}
                </button>
                <button
                  type="button"
                  className="px-2 py-1 rounded-md cursor-pointer bg-primary text-neutral"
                  onClick={() => void agree()}
                >
                  {t('voice.disclosure.agree')}
                </button>
              </div>
            </>
          ) : (
            <div className="flex items-start justify-between gap-2">
              <p role="alert">{t(NOTICE_KEYS[notice], { provider })}</p>
              <button type="button" aria-label={t('voice.dismiss')} className="cursor-pointer" onClick={() => setNotice(null)}>
                ×
              </button>
            </div>
          )}
        </div>,
      )}
    </span>
  );

  function card(node: ReactElement) {
    return slot ? createPortal(node, slot) : node;
  }
}
