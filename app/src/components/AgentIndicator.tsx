// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { memo, useId } from 'react';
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

const AgentConfirmation = memo(function AgentConfirmation({
  confirmation,
  onConfirm,
  onReject,
}: {
  confirmation: AgentConfirmationEvent;
  onConfirm: (actionId: string) => void;
  onReject: (actionId: string) => void;
}) {
  const { t } = useI18n();
  const titleId = useId();
  const descId = useId();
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
        {confirmation.description}
        <span className="sr-only"> {t('agent.confirm.hint')}</span>
      </p>
      <div className="flex gap-2 mt-1">
        <button
          onClick={() => onConfirm(confirmation.action_id)}
          className="flex-1 px-3 py-1.5 rounded-md text-xs font-medium bg-[rgb(var(--ph-rgb-warning)/0.2)] text-text-primary hover:bg-[rgb(var(--ph-rgb-warning)/0.3)] transition-colors cursor-pointer"
        >
          {t('agent.confirm.allow')}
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
              confirmation={pendingConfirmation}
              onConfirm={onConfirm}
              onReject={onReject}
            />
          )}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
