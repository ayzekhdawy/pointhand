// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { TerminalPane } from '../TerminalPane';
import { initialShell, shellReducer, type ShellState } from '../../hooks/useShellSessions';

function state(running: boolean): ShellState {
  let s = shellReducer(initialShell, { type: 'started', id: 1, task_id: 1, title: 'Build', command: 'npm run build', cwd: 'C:\\w', risk: 'R2', origin: 'worker' });
  s = shellReducer(s, { type: 'output', id: 1, data: String.fromCharCode(27) + '[32mok' + String.fromCharCode(27) + '[0m done' });
  if (!running) s = shellReducer(s, { type: 'ended', id: 1, end: 'exited', exit_code: 0, duration_ms: 10 });
  return s;
}

describe('TerminalPane', () => {
  it('renders nothing while closed', () => {
    const { container } = render(<TerminalPane state={initialShell} dispatch={() => {}} onStop={() => {}} />);
    expect(container.firstChild).toBeNull();
  });

  it('shows the command, risk, coloured output and Stop', () => {
    const onStop = vi.fn();
    render(<TerminalPane state={state(true)} dispatch={() => {}} onStop={onStop} />);
    expect(screen.getByText('npm run build')).toBeTruthy();
    expect(screen.getByText('R2')).toBeTruthy();
    expect(screen.getByText('ok').className).toMatch(/success/);
    fireEvent.click(screen.getByText('Stop'));
    expect(onStop).toHaveBeenCalledWith(1);
  });

  it('a finished tab can be closed and shows the exit code', () => {
    const dispatch = vi.fn();
    render(<TerminalPane state={state(false)} dispatch={dispatch} onStop={() => {}} />);
    expect(screen.getByRole('status').textContent).toBe('Finished (exit 0)');
    fireEvent.click(screen.getByText('Close'));
    expect(dispatch).toHaveBeenCalledWith({ type: 'close', id: 1 });
  });

  it('explains a command that asked for input', () => {
    const s = shellReducer(state(true), { type: 'ended', id: 1, end: 'waiting_for_input', exit_code: null, duration_ms: 1, prompt: 'Password:' });
    render(<TerminalPane state={s} dispatch={() => {}} onStop={() => {}} />);
    expect(screen.getByRole('alert').textContent).toMatch(/Password:/);
  });

  it('copies the output without colour codes', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    render(<TerminalPane state={state(false)} dispatch={() => {}} onStop={() => {}} />);
    fireEvent.click(screen.getByText('Copy output'));
    expect(writeText).toHaveBeenCalledWith('ok done');
  });
});
