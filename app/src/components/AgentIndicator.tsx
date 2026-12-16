// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { memo, useEffect, useId, useState } from 'react';
import { useDevMode } from '../hooks/useDevMode';
import { useAutonomy } from '../hooks/useAutonomy';
import { useI18n, type MessageKey } from '../i18n';
import { motion, AnimatePresence } from 'framer-motion';
import type {
  AgentStatus,
  AgentConfirmationEvent,
} from '../hooks/useAgentMode';

interface AgentIndicatorProps {
  isActive: boolean;
  status: AgentStatus;
  lastAction: string | null;
  reasoning: string | null;
  pendingConfirmation: AgentConfirmationEvent | null;
  onStop: () => void;
  onConfirm: (actionId: string) => void;
  onReject: (actionId: string) => void;
  /** Points at the confirmation's target on screen again. */
  onShowTarget?: (actionId: string) => void;
}

const statusKey = (s: AgentStatus) => ('agent.status.' + s) as MessageKey;

const statusColors: Record<AgentStatus, string> = {
  idle: 'bg-[var(--ph-color-text-secondary)]',
  capturing: 'bg-[var(--ph-color-warning)]',
  analyzing: 'bg-[var(--ph-color-warning)]',
  executing: 'bg-[var(--ph-color-warning)]',
  waiting_confirmation: 'bg-[var(--ph-color-warning)]',
  done: 'bg-[var(--ph-color-success)]',
  error: 'bg-[var(--ph-color-danger)]',
};

/** Seconds before Allow can be pressed, so a reflex click never approves. */
export const CONFIRM_ARM_SECONDS = 3;

/** "Button "Send" in Outlook": the card's target line. */
export function targetLine(target: AgentConfirmationEvent['target']): string | null {
  if (!target) return null;
  const element = target.element ? (target.role ? target.role + ' "' + target.element + '"' : '"' + target.element + '"') : null;
  const where = target.title || target.app;
  if (element && where) return element + ' · ' + where;
  return element ?? (where || null);
}

const AgentConfirmation = memo(function AgentConfirmation({
  confirmation,
  onConfirm,
  onReject,
  onShowTarget,
}: {
  confirmation: AgentConfirmationEvent;
  onConfirm: (actionId: string) => void;
  onReject: (actionId: string) => void;
  onShowTarget?: (actionId: string) => void;
}) {
  const { t } = useI18n();
  const titleId = useId();
  const descId = useId();
  const dev = useDevMode();
  const autonomy = useAutonomy();
  // No countdown in Fluid (the card only appears for money, permanent
  // deletes and administrator rights) or with the Developer mode switch.
  const noWait = autonomy.mode === 'fluid' || (dev.enabled && dev.switches.no_countdown);
  const [left, setLeft] = useState(CONFIRM_ARM_SECONDS);
  useEffect(() => {
    const id = setInterval(() => {
      setLeft((s) => {
        if (s <= 1) {
          clearInterval(id);
          return 0;
        }
        return s - 1;
      });
    }, 1000);
    return () => clearInterval(id);
  }, []);
  const armed = noWait || left === 0;
  const line = targetLine(confirmation.target);
  const canShow = confirmation.target?.element_index != null && confirmation.target?.window_id != null;
  // Screen readers announce the title and the action; focus starts on Deny so
  // a stray Enter never approves anything.
  return (
    <div
      role="alertdialog"
      aria-labelledby={titleId}
      aria-describedby={descId}
      className="flex flex-col gap-2 p-3 bg-[rgb(var(--ph-rgb-warning)/0.1)] border border-[rgb(var(--ph-rgb-warning)/0.3)] rounded-lg"
    >
      <p
        id={titleId}
        className="text-xs text-[var(--ph-color-warning)] font-medium"
      >
        {t('agent.confirm.title')}
      </p>
      <p id={descId} className="text-xs text-text-primary leading-relaxed">
        {confirmation.action ? (
          <span className="block font-medium">{confirmation.action}</span>
        ) : null}
        {confirmation.description}
        <span className="sr-only"> {t('agent.confirm.hint')}</span>
      </p>
      {line ? (
        <div className="flex items-center gap-2">
          <span className="flex-1 truncate text-xs text-text-secondary" title={line}>
            {t('agent.confirm.target', { target: line })}
          </span>
          {canShow && onShowTarget ? (
            <button
              type="button"
              onClick={() => onShowTarget(confirmation.action_id)}
              onMouseEnter={() => onShowTarget(confirmation.action_id)}
              className="px-2 py-1 rounded-md text-xs font-medium bg-[rgb(var(--ph-rgb-fg)/0.08)] text-text-secondary hover:text-text-primary transition-colors cursor-pointer"
            >
              {t('agent.confirm.show')}
            </button>
          ) : null}
        </div>
      ) : null}
      <div className="flex gap-2 mt-1">
        <button
          disabled={!armed}
          onClick={() => {
            if (armed) onConfirm(confirmation.action_id);
          }}
          className="flex-1 disabled:opacity-50 disabled:cursor-not-allowed px-3 py-1.5 rounded-md text-xs font-medium bg-[rgb(var(--ph-rgb-warning)/0.2)] text-text-primary hover:bg-[rgb(var(--ph-rgb-warning)/0.3)] transition-colors cursor-pointer"
        >
          {t('agent.confirm.allow')}
          {armed ? null : (
            <span aria-hidden="true" className="ml-1 tabular-nums">
              ({left})
            </span>
          )}
        </button>
        <button
          autoFocus
          onClick={() => onReject(confirmation.action_id)}
          className="flex-1 px-3 py-1.5 rounded-md text-xs font-medium bg-[rgb(var(--ph-rgb-fg)/0.08)] text-text-secondary hover:text-[var(--ph-color-danger)] hover:bg-[rgb(var(--ph-rgb-danger)/0.1)] transition-colors cursor-pointer"
        >
          {t('agent.confirm.deny')}
        </button>
      </div>
    </div>
  );
});

export function AgentIndicator({
  isActive,
  status,
  lastAction,
  reasoning,
  pendingConfirmation,
  onStop,
  onConfirm,
  onReject,
  onShowTarget,
}: AgentIndicatorProps) {
  const { t } = useI18n();
  return (
    <AnimatePresence>
      {isActive && (
        <motion.div
          initial={{ opacity: 0, y: -8 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -8 }}
          transition={{ duration: 0.2 }}
          className="flex flex-col gap-1"
        >
          <div
            role="status"
            aria-live="polite"
            aria-label={t('agent.region')}
            className="flex items-center gap-2 px-3 py-1.5 bg-[rgb(var(--ph-rgb-warning)/0.1)] border border-[rgb(var(--ph-rgb-warning)/0.3)] rounded-lg text-sm"
          >
            <span
              aria-hidden
              className={`w-2 h-2 rounded-full ${statusColors[status]} animate-pulse`}
            />
            <span className="text-[var(--ph-color-warning)] font-medium">
              {t(statusKey(status))}
            </span>
            {lastAction && (
              <span className="text-text-secondary text-xs truncate max-w-[200px]">
                {lastAction}
              </span>
            )}
            {reasoning && status === 'analyzing' && (
              <span className="text-text-secondary text-xs truncate max-w-[300px]">
                {reasoning}
              </span>
            )}
            <button
              onClick={onStop}
              aria-label={t('agent.stopLabel')}
              className="ml-auto text-text-secondary hover:text-[var(--ph-color-danger)] transition-colors text-xs font-medium"
            >
              {t('agent.stop')}
            </button>
          </div>
          {pendingConfirmation && (
            <AgentConfirmation
              key={pendingConfirmation.action_id}
              confirmation={pendingConfirmation}
              onConfirm={onConfirm}
              onReject={onReject}
              onShowTarget={onShowTarget}
            />
          )}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
