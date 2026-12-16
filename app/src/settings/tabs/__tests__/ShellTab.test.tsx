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
      if (cmd === 'get_shell_settings') return { scope: 'folders', allow: [], deny: [] };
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

describe('ShellTab settings', () => {
  let stored: { scope: string; allow: { command: string; folder: string }[]; deny: string[] };
  beforeEach(() => {
    stored = { scope: 'folders', allow: [{ command: 'npm test', folder: 'C:\\p' }], deny: ['git push*'] };
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { settings?: typeof stored }) => {
      if (cmd === 'list_command_log') return [];
      if (cmd === 'get_shell_settings') return stored;
      if (cmd === 'set_shell_settings') {
        if (args?.settings?.deny.includes('bad')) throw 'a blocked pattern needs some text besides *';
        stored = args!.settings!;
        return stored;
      }
      return 1;
    });
  });

  it('shows the saved scope and lists', async () => {
    render(<ShellTab />);
    await waitFor(() => expect(screen.getByText('npm test')).toBeTruthy());
    expect(screen.getByText('git push*')).toBeTruthy();
    expect((screen.getByLabelText('Only my PointHand folders') as HTMLInputElement).checked).toBe(true);
  });

  it('switches to the whole computer', async () => {
    render(<ShellTab />);
    await waitFor(() => screen.getByText('npm test'));
    fireEvent.click(screen.getByLabelText('Whole computer'));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_shell_settings', { settings: expect.objectContaining({ scope: 'computer' }) }),
    );
  });

  it('adds and removes an always-allowed command', async () => {
    render(<ShellTab />);
    await waitFor(() => screen.getByText('npm test'));
    fireEvent.change(screen.getByLabelText('Command'), { target: { value: ' npm run build ' } });
    fireEvent.change(screen.getByLabelText('Folder'), { target: { value: 'D:\\proj' } });
    fireEvent.click(screen.getByText('Allow'));
    await waitFor(() => expect(screen.getByText('npm run build')).toBeTruthy());
    expect(stored.allow).toContainEqual({ command: 'npm run build', folder: 'D:\\proj' });
    fireEvent.click(screen.getByLabelText('Remove npm test'));
    await waitFor(() => expect(screen.queryByText('npm test')).toBeNull());
  });

  it('does not save an allow entry without a folder', async () => {
    render(<ShellTab />);
    await waitFor(() => screen.getByText('npm test'));
    fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'npm ci' } });
    fireEvent.click(screen.getByText('Allow'));
    expect(mockInvoke).not.toHaveBeenCalledWith('set_shell_settings', expect.anything());
  });

  it('adds a blocked pattern and shows a rejected one', async () => {
    render(<ShellTab />);
    await waitFor(() => screen.getByText('npm test'));
    fireEvent.change(screen.getByLabelText('Pattern'), { target: { value: 'curl *' } });
    fireEvent.click(screen.getByText('Block'));
    await waitFor(() => expect(screen.getByText('curl *')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Pattern'), { target: { value: 'bad' } });
    fireEvent.click(screen.getByText('Block'));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/besides/));
    expect((screen.getByLabelText('Pattern') as HTMLInputElement).value).toBe('bad');
  });
});
