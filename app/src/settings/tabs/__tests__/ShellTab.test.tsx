// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { ShellTab } from '../ShellTab';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;
const row = { id: 1, ts: 1700000000000, task_id: 2, origin: 'worker', tool: 'fs_delete', command: 'fs_delete C:\\a.txt (to the Recycle Bin)', cwd: '', risk: 'R2', decision: 'approved', exit_code: 0, duration_ms: 4 };

describe('ShellTab command log', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'list_command_log') return [row];
      if (cmd === 'export_command_log') return 'id,ts\n';
      return 1;
    });
  });

  it('lists entries', async () => {
    render(<ShellTab />);
    await waitFor(() => expect(screen.getByText(row.command)).toBeTruthy());
    expect(screen.getByText('approved')).toBeTruthy();
    expect(mockInvoke).toHaveBeenCalledWith('list_command_log', { limit: 100, offset: 0 });
  });

  it('clears only on the second click', async () => {
    render(<ShellTab />);
    await waitFor(() => screen.getByText(row.command));
    fireEvent.click(screen.getByText('Clear log'));
    expect(mockInvoke).not.toHaveBeenCalledWith('clear_command_log');
    fireEvent.click(screen.getByText('Click again to clear'));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('clear_command_log'));
  });

  it('exports CSV', async () => {
    const create = vi.fn(() => 'blob:x');
    Object.assign(URL, { createObjectURL: create, revokeObjectURL: vi.fn() });
    render(<ShellTab />);
    fireEvent.click(screen.getByText('Export CSV'));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('export_command_log', { format: 'csv' }));
    await waitFor(() => expect(create).toHaveBeenCalled());
  });

  it('shows an error when the log is not open', async () => {
    mockInvoke.mockRejectedValue('the command log is not open');
    render(<ShellTab />);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/not open/));
  });
});
