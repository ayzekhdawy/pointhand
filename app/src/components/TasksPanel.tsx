// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { memo, useState } from 'react';
import { useI18n, type MessageKey } from '../i18n';
import type { PendingQuestion, TaskRecord } from '../hooks/useTasks';

interface TasksPanelProps {
  tasks: TaskRecord[];
  questions: PendingQuestion[];
  /** Streamed model text per task. */
  live?: Record<number, string>;
  onCancel: (taskId: number) => void;
  onPause: (taskId: number) => void;
  onResume: (taskId: number) => void;
  onStopAll: () => void;
  onAnswer: (taskId: number, answer: string) => void;
}

const buttonCls =
  'px-2 py-1 rounded-md text-xs font-medium bg-[rgb(var(--ph-rgb-fg)/0.08)] text-text-secondary hover:text-text-primary transition-colors cursor-pointer';

const QuestionRow = memo(function QuestionRow({
  q,
  onAnswer,
}: {
  q: PendingQuestion;
  onAnswer: (taskId: number, answer: string) => void;
}) {
  const { t } = useI18n();
  const [text, setText] = useState('');
  return (
    <div className="flex flex-col gap-1 mt-1">
      <p className="text-xs text-text-primary">{q.question}</p>
      {q.options.length > 0 ? (
        <div className="flex flex-wrap gap-1">
          {q.options.map((o) => (
            <button key={o} type="button" className={buttonCls} onClick={() => onAnswer(q.task_id, o)}>
              {o}
            </button>
          ))}
        </div>
      ) : (
        <form
          className="flex gap-1"
          onSubmit={(e) => {
            e.preventDefault();
            if (text.trim()) onAnswer(q.task_id, text.trim());
          }}
        >
          <input
            aria-label={t('tasks.answerLabel')}
            value={text}
            onChange={(e) => setText(e.target.value)}
            className="flex-1 bg-transparent border-b border-[rgb(var(--ph-rgb-fg)/0.2)] text-xs text-text-primary focus:outline-none"
          />
          <button type="submit" className={buttonCls}>
            {t('tasks.send')}
          </button>
        </form>
      )}
    </div>
  );
});

/** Running tasks with Stop per task, Stop all, and worker questions. */
export const TasksPanel = memo(function TasksPanel({
  tasks,
  questions,
  live = {},
  onCancel,
  onPause,
  onResume,
  onStopAll,
  onAnswer,
}: TasksPanelProps) {
  const { t } = useI18n();
  if (tasks.length === 0) return null;
  return (
    <section
      aria-label={t('tasks.region')}
      className="flex flex-col gap-2 p-3 mx-3 mb-2 rounded-lg bg-[rgb(var(--ph-rgb-fg)/0.04)] border border-[rgb(var(--ph-rgb-fg)/0.08)]"
    >
      <div className="flex items-center justify-between">
        <h2 className="text-xs font-medium text-text-primary">{t('tasks.title', { count: tasks.length })}</h2>
        <button type="button" className={buttonCls} onClick={onStopAll}>
          {t('tasks.stopAll')}
        </button>
      </div>
      <ul className="flex flex-col gap-2">
        {tasks.map((task) => (
          <li key={task.id} className="flex flex-col gap-1">
            <div className="flex items-center gap-2">
              <span className="flex-1 truncate text-xs text-text-primary" title={task.goal}>
                {task.title}
              </span>
              <span className="text-xs text-text-secondary" role="status">
                {t(('tasks.state.' + task.state) as MessageKey)}
              </span>
              {task.state === 'paused' ? (
                <button type="button" className={buttonCls} onClick={() => onResume(task.id)} aria-label={t('tasks.resumeLabel', { title: task.title })}>
                  {t('tasks.resume')}
                </button>
              ) : (
                <button type="button" className={buttonCls} onClick={() => onPause(task.id)} aria-label={t('tasks.pauseLabel', { title: task.title })}>
                  {t('tasks.pause')}
                </button>
              )}
              <button type="button" className={buttonCls} onClick={() => onCancel(task.id)} aria-label={t('tasks.stopLabel', { title: task.title })}>
                {t('tasks.stop')}
              </button>
            </div>
            {live[task.id] || task.last_note ? (
              <p className="text-xs text-text-secondary truncate">{live[task.id] || task.last_note}</p>
            ) : null}
            {questions
              .filter((q) => q.task_id === task.id)
              .map((q) => (
                <QuestionRow key={q.id} q={q} onAnswer={onAnswer} />
              ))}
          </li>
        ))}
      </ul>
    </section>
  );
});
