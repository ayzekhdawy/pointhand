// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { motion } from 'framer-motion';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { AgentStatus } from '../hooks/useAgentMode';
import { useI18n, type MessageKey } from '../i18n';
import type { VoiceStateName } from '../hooks/useVoice';

interface MinibarViewProps {
  status: AgentStatus | null;
  lastMessage: string | null;
  onClick: () => void;
  /** Tasks are running: show Stop and Pause/Resume. */
  running?: boolean;
  /** Every running task is paused. */
  paused?: boolean;
  onStop?: () => void;
  onPauseToggle?: () => void;
  /** Debug recording is saving screen frames to disk. */
  recording?: boolean;
  /** Shell commands running now (opens the terminal pane on click). */
  commands?: number;
  /** A Developer mode relaxation is on. */
  devMode?: boolean;
  /** What the agent is doing right now (a few words, no typed text). */
  caption?: string | null;
  /** Realtime voice state; nothing is shown while voice is off. */
  voiceState?: VoiceStateName;
}

const statusDotColors: Record<string, string> = {
  idle: 'bg-[var(--ph-color-success)]',
  capturing: 'bg-[var(--ph-color-warning)]',
  analyzing: 'bg-[var(--ph-color-warning)]',
  executing: 'bg-[var(--ph-color-warning)]',
  done: 'bg-[var(--ph-color-success)]',
  error: 'bg-[var(--ph-color-danger)]',
};

const cornerBtn =
  'absolute w-5 h-5 rounded-full flex items-center justify-center text-[9px] leading-none text-white shadow focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--ph-color-text)] cursor-pointer';

export function MinibarView({ status, onClick, running = false, paused = false, onStop, onPauseToggle, recording = false, commands = 0, devMode = false, caption = null, voiceState = 'off' }: MinibarViewProps) {
  const { t } = useI18n();
  const dotColor = status ? statusDotColors[status] ?? 'bg-[var(--ph-color-text-secondary)]' : 'bg-[var(--ph-color-success)]';
  const isPulsing = status === 'executing' || status === 'analyzing' || status === 'capturing';

  const handlePointerDown = (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();

    const startX = e.clientX;
    const startY = e.clientY;
    let resolved = false;

    const onMove = (moveEvent: PointerEvent) => {
      if (resolved) return;
      const dx = moveEvent.clientX - startX;
      const dy = moveEvent.clientY - startY;
      if (Math.abs(dx) > 3 || Math.abs(dy) > 3) {
        resolved = true;
        cleanup();
        // Start native drag — OS handles the rest including pointer-up.
        void getCurrentWindow().startDragging();
      }
    };

    const onUp = () => {
      if (resolved) return;
      resolved = true;
      cleanup();
      onClick();
    };

    const cleanup = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  };

  // The corner buttons must not start a drag or restore the window.
  const own = (e: React.PointerEvent) => e.stopPropagation();

  return (
    <motion.div
      initial={{ opacity: 0, scale: 0.8 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{ opacity: 0, scale: 0.8 }}
      transition={{ duration: 0.15 }}
      onPointerDown={handlePointerDown}
      className="relative w-12 h-12 rounded-full bg-[var(--ph-surface-window)] cursor-pointer select-none flex items-center justify-center"
      title="PointHand — click to restore, drag to move"
    >
      <img
        src="pointhand-logo.png"
        alt="PointHand"
        className="w-7 h-7 rounded-full pointer-events-none"
        draggable={false}
      />
      <span
        className={`absolute top-0 right-0 w-3 h-3 rounded-full ${dotColor} border-2 border-surface-base ${isPulsing ? 'animate-pulse' : ''}`}
      />
      {recording ? (
        <span
          role="img"
          aria-label={t('minibar.recording')}
          title={t('minibar.recording')}
          className="absolute top-0 left-0 w-3 h-3 rounded-full bg-[var(--ph-color-danger)] border-2 border-surface-base"
        />
      ) : null}
      {caption ? (
        <span
          role="status"
          aria-live="polite"
          className="absolute left-full top-1/2 -translate-y-1/2 ml-1 max-w-48 truncate px-2 py-0.5 rounded-md text-[10px] whitespace-nowrap pointer-events-none border border-surface-base"
          style={{ background: 'var(--ph-color-surface-raised, rgb(var(--ph-rgb-fg) / 0.12))', color: 'var(--ph-color-text)' }}
        >
          {caption}
        </span>
      ) : null}
      {voiceState !== 'off' ? (
        <span
          role="status"
          aria-live="polite"
          data-testid="minibar-voice"
          className="absolute right-full top-1/2 -translate-y-1/2 mr-1 px-1.5 py-0.5 rounded-md text-[9px] whitespace-nowrap pointer-events-none border border-surface-base"
          style={{
            background: 'var(--ph-color-surface-raised, rgb(var(--ph-rgb-fg) / 0.12))',
            color: voiceState === 'error' ? 'var(--ph-color-danger)' : 'var(--ph-color-text)',
          }}
        >
          {voiceState !== 'paused' && voiceState !== 'error' ? (
            <span
              aria-hidden="true"
              data-testid="minibar-mic-dot"
              className="inline-block w-1.5 h-1.5 rounded-full mr-1 align-middle"
              style={{ background: 'var(--ph-color-danger)' }}
            />
          ) : null}
          {t(('voice.state.' + voiceState) as MessageKey)}
        </span>
      ) : null}
      {devMode ? (
        <span
          role="img"
          aria-label={t('minibar.devMode')}
          title={t('minibar.devMode')}
          className="absolute bottom-0 right-0 h-3 px-0.5 rounded-full text-[7px] leading-3 font-bold bg-[var(--ph-color-danger)] text-white border border-surface-base"
        >
          DEV
        </span>
      ) : null}
      {commands > 0 ? (
        <span
          role="status"
          aria-label={t('minibar.commands', { n: commands })}
          title={t('minibar.commands', { n: commands })}
          className="absolute bottom-0 left-0 min-w-3 h-3 px-0.5 rounded-full text-[8px] leading-3 text-center font-bold bg-[var(--ph-color-warning)] text-black border border-surface-base"
        >
          {commands}
        </span>
      ) : null}
      {running && onStop ? (
        <button
          type="button"
          aria-label={t('tasks.stopAll')}
          title={t('tasks.stopAll')}
          onPointerDown={own}
          onClick={(e) => {
            e.stopPropagation();
            onStop();
          }}
          className={`${cornerBtn} bottom-0 right-0 bg-[var(--ph-color-danger)]`}
        >
          <span aria-hidden="true" className="block w-2 h-2 bg-white rounded-[1px]" />
        </button>
      ) : null}
      {running && onPauseToggle ? (
        <button
          type="button"
          aria-label={paused ? t('tasks.resumeAll') : t('tasks.pauseAll')}
          title={paused ? t('tasks.resumeAll') : t('tasks.pauseAll')}
          aria-pressed={paused}
          onPointerDown={own}
          onClick={(e) => {
            e.stopPropagation();
            onPauseToggle();
          }}
          className={`${cornerBtn} bottom-0 left-0 bg-[var(--ph-color-warning)]`}
        >
          <span aria-hidden="true">{paused ? '▶' : '❚❚'}</span>
        </button>
      ) : null}
    </motion.div>
  );
}
