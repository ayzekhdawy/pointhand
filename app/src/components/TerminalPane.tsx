// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { memo, useEffect, useRef, useState } from 'react';
import { useI18n, type MessageKey } from '../i18n';
import { keyedSegments, stripAnsi } from '../lib/ansi';
import type { ShellAction, ShellState } from '../hooks/useShellSessions';

interface TerminalPaneProps {
  state: ShellState;
  dispatch: (a: ShellAction) => void;
  onStop: (id: number | null) => void;
}

const btn =
  'px-2 py-1 rounded-md text-xs font-medium bg-[rgb(var(--ph-rgb-fg)/0.08)] text-text-secondary hover:text-text-primary transition-colors cursor-pointer';

const COLOUR_CLASS: Record<string, string> = {
  red: 'text-[var(--ph-color-danger)]',
  'bright-red': 'text-[var(--ph-color-danger)]',
  green: 'text-[var(--ph-color-success)]',
  'bright-green': 'text-[var(--ph-color-success)]',
  yellow: 'text-[var(--ph-color-warning)]',
  'bright-yellow': 'text-[var(--ph-color-warning)]',
  blue: 'text-[var(--ph-color-info)]',
  'bright-blue': 'text-[var(--ph-color-info)]',
  cyan: 'text-[var(--ph-color-accent-text)]',
  'bright-cyan': 'text-[var(--ph-color-accent-text)]',
  magenta: 'text-[var(--ph-color-thinking)]',
  'bright-magenta': 'text-[var(--ph-color-thinking)]',
  black: 'text-text-secondary',
  'bright-black': 'text-text-secondary',
};

const RISK_CLASS: Record<string, string> = {
  R0: 'bg-[rgb(var(--ph-rgb-fg)/0.08)] text-text-secondary',
  R1: 'bg-[rgb(var(--ph-rgb-fg)/0.08)] text-text-primary',
  R2: 'bg-[var(--ph-color-warning)]/20 text-text-primary',
  R3: 'bg-[var(--ph-color-danger)]/20 text-text-primary',
};

/** Live output of shell commands: one tab per command, Copy and Stop. */
export const TerminalPane = memo(function TerminalPane({ state, dispatch, onStop }: TerminalPaneProps) {
  const { t } = useI18n();
  const bodyRef = useRef<HTMLPreElement>(null);
  const [copied, setCopied] = useState(false);
  const tab = state.tabs.find((x) => x.id === state.active) ?? null;
  useEffect(() => {
    const el = bodyRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [tab?.output]);
  if (!state.open || state.tabs.length === 0) return null;
  const status = (x: typeof tab) =>
    !x ? '' : x.running ? t('shell.running') : t(('shell.end.' + (x.end ?? 'exited')) as MessageKey, { code: String(x.exitCode ?? '') });
  return (
    <section aria-label={t('shell.region')} className="flex flex-col gap-1 p-2 mx-3 mb-2 rounded-lg bg-[rgb(var(--ph-rgb-fg)/0.04)] border border-[rgb(var(--ph-rgb-fg)/0.08)]">
      <div className="flex items-center gap-1">
        <div role="tablist" aria-label={t('shell.tabs')} className="flex flex-1 gap-1 overflow-x-auto">
          {state.tabs.map((x) => (
            <button
              key={x.id}
              type="button"
              role="tab"
              aria-selected={x.id === state.active}
              onClick={() => dispatch({ type: 'select', id: x.id })}
              className={btn + (x.id === state.active ? ' text-text-primary bg-[rgb(var(--ph-rgb-fg)/0.14)]' : '')}
              title={x.command}
            >
              {x.running ? '● ' : ''}
              {x.title}
            </button>
          ))}
        </div>
        <button type="button" className={btn} aria-pressed={state.pinned} onClick={() => dispatch({ type: 'pin', pinned: !state.pinned })}>
          {state.pinned ? t('shell.unpin') : t('shell.pin')}
        </button>
        <button type="button" className={btn} onClick={() => dispatch({ type: 'toggle' })}>
          {t('shell.hide')}
        </button>
      </div>
      {tab ? (
        <div role="tabpanel" className="flex flex-col gap-1">
          <div className="flex items-center gap-2">
            <span className={'px-1.5 py-0.5 rounded text-[10px] font-semibold ' + (RISK_CLASS[tab.risk] ?? RISK_CLASS.R2)} title={t('shell.riskHint')}>
              {tab.risk}
            </span>
            <code className="flex-1 truncate text-xs text-text-primary" title={tab.command}>
              {tab.command}
            </code>
            <span role="status" className="text-xs text-text-secondary">
              {status(tab)}
            </span>
            <button
              type="button"
              className={btn}
              onClick={() => {
                void navigator.clipboard?.writeText(stripAnsi(tab.output)).then(() => setCopied(true)).catch(() => {});
              }}
            >
              {copied ? t('shell.copied') : t('shell.copy')}
            </button>
            {tab.running ? (
              <button type="button" className={btn + ' hover:text-[var(--ph-color-danger)]'} onClick={() => onStop(tab.id)}>
                {t('shell.stop')}
              </button>
            ) : (
              <button type="button" className={btn} onClick={() => dispatch({ type: 'close', id: tab.id })}>
                {t('shell.close')}
              </button>
            )}
          </div>
          {tab.end === 'waiting_for_input' ? (
            <p role="alert" className="text-xs text-text-primary px-2 py-1 rounded-md bg-[var(--ph-color-warning)]/15">
              {t('shell.waiting', { prompt: tab.prompt ?? '' })}
            </p>
          ) : null}
          <pre ref={bodyRef} aria-live="off" className="max-h-56 overflow-auto text-[11px] leading-snug font-mono whitespace-pre-wrap break-all text-text-primary bg-black/30 rounded-md p-2">
            {keyedSegments(tab.output).map((s) => (
              <span key={s.key} className={(s.fg ? COLOUR_CLASS[s.fg] ?? '' : '') + (s.bold ? ' font-bold' : '')}>
                {s.text}
              </span>
            ))}
          </pre>
          <span className="text-[10px] text-text-secondary truncate" title={tab.cwd}>
            {t('shell.cwd', { cwd: tab.cwd })}
          </span>
        </div>
      ) : null}
    </section>
  );
});
