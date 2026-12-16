// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { memo } from 'react';
import type { ConversationSummary } from '../types/history';
import { formatRelativeTime } from '../utils/formatRelativeTime';
import { useI18n } from '../i18n';

/** Hoisted static delete icon — avoids re-allocation on every render. */
const DELETE_ICON = (
  <svg
    width="10"
    height="10"
    viewBox="0 0 10 10"
    fill="none"
    aria-hidden="true"
  >
    <path
      d="M1.5 1.5L8.5 8.5M8.5 1.5L1.5 8.5"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
    />
  </svg>
);

interface ConversationItemProps {
  /** The conversation summary to render. */
  conversation: ConversationSummary;
  /** Called with the conversation id when the row is clicked. */
  onSelect: (id: string) => void;
  /** Called with the conversation id when the delete button is clicked. */
  onDelete: (id: string) => void;
  /** When true, renders the row with an active/highlighted style. */
  isActive?: boolean;
}

/**
 * Renders a single conversation row in the history panel.
 *
 * Displays the conversation title (falling back to "Untitled"), a relative
 * timestamp, and a delete button revealed on hover. The entire row is a
 * button for keyboard accessibility.
 */
export const ConversationItem = memo(function ConversationItem({
  conversation,
  onSelect,
  onDelete,
  isActive = false,
}: ConversationItemProps) {
  const { t } = useI18n();
  const title = conversation.title ?? t('history.untitled');

  return (
    <div className="history-item group flex items-center gap-2 w-full">
      <button
        type="button"
        onClick={() => onSelect(conversation.id)}
        aria-label={title}
        aria-current={isActive ? 'true' : undefined}
        className={`flex-1 min-w-0 flex flex-col gap-0.5 text-left px-3 py-2 rounded-lg transition-colors duration-150 cursor-pointer ${
          isActive
            ? 'bg-primary/10 border-l-2 border-primary'
            : 'hover:bg-white/5'
        }`}
      >
        <span
          className={`text-xs truncate leading-snug ${isActive ? 'text-primary font-medium' : 'text-text-primary'}`}
        >
          {title}
        </span>
        <span className="text-[10px] text-text-secondary leading-none">
          {formatRelativeTime(conversation.updated_at)}
        </span>
      </button>

      <button
        type="button"
        onClick={() => onDelete(conversation.id)}
        aria-label={t('history.delete')}
        className="shrink-0 mr-2 p-1 rounded text-text-secondary opacity-0 group-hover:opacity-100 hover:text-[var(--ph-color-danger)] hover:bg-[rgb(var(--ph-rgb-danger)/0.1)] transition-colors duration-150 cursor-pointer"
      >
        {DELETE_ICON}
      </button>
    </div>
  );
});
