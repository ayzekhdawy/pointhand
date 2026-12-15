// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { TasksPanel } from '../TasksPanel';
import type { TaskRecord } from '../../hooks/useTasks';

const task = (id: number, state: TaskRecord['state'], note: string | null = null): TaskRecord => ({
  id,
  title: 'Task ' + id,
  goal: 'goal ' + id,
  state,
  provider: 'ollama',
  created_at: 1,
  updated_at: 1,
  last_note: note,
  result_summary: null,
});

function setup(tasks: TaskRecord[], questions = [] as { id: number; task_id: number; question: string; options: string[] }[]) {
  const fns = { onCancel: vi.fn(), onPause: vi.fn(), onResume: vi.fn(), onStopAll: vi.fn(), onAnswer: vi.fn() };
  const view = render(<TasksPanel tasks={tasks} questions={questions} {...fns} />);
  return { ...fns, view };
}

describe('TasksPanel', () => {
  it('renders nothing without tasks', () => {
    const { view } = setup([]);
    expect(view.container.innerHTML).toBe('');
  });

  it('lists tasks with state and stops one or all', () => {
    const f = setup([task(1, 'running', 'Opening Mail'), task(2, 'paused')]);
    expect(screen.getByRole('region', { name: 'Tasks' })).toBeTruthy();
    expect(screen.getByText('Tasks (2)')).toBeTruthy();
    expect(screen.getByText('Working')).toBeTruthy();
    expect(screen.getByText('Opening Mail')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Stop Task 1' }));
    expect(f.onCancel).toHaveBeenCalledWith(1);
    fireEvent.click(screen.getByRole('button', { name: 'Pause Task 1' }));
    expect(f.onPause).toHaveBeenCalledWith(1);
    fireEvent.click(screen.getByRole('button', { name: 'Resume Task 2' }));
    expect(f.onResume).toHaveBeenCalledWith(2);
    fireEvent.click(screen.getByRole('button', { name: 'Stop all' }));
    expect(f.onStopAll).toHaveBeenCalled();
  });

  it('answers a question with an option', () => {
    const f = setup([task(3, 'waiting_user')], [{ id: 9, task_id: 3, question: 'Which file?', options: ['A.txt', 'B.txt'] }]);
    expect(screen.getByText('Needs you')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'B.txt' }));
    expect(f.onAnswer).toHaveBeenCalledWith(3, 'B.txt');
  });

  it('answers a free question and ignores blanks', () => {
    const f = setup([task(4, 'waiting_user')], [{ id: 10, task_id: 4, question: 'Subject?', options: [] }]);
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(f.onAnswer).not.toHaveBeenCalled();
    fireEvent.change(screen.getByRole('textbox', { name: 'Your answer' }), { target: { value: ' Plan ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(f.onAnswer).toHaveBeenCalledWith(4, 'Plan');
  });

  it('shows streamed text in place of the last note', () => {
    render(
      <TasksPanel
        tasks={[task(5, 'running', 'old note')]}
        questions={[]}
        live={{ 5: 'Looking for Send' }}
        onCancel={vi.fn()}
        onPause={vi.fn()}
        onResume={vi.fn()}
        onStopAll={vi.fn()}
        onAnswer={vi.fn()}
      />,
    );
    expect(screen.getByText('Looking for Send')).toBeTruthy();
    expect(screen.queryByText('old note')).toBeNull();
  });
});
