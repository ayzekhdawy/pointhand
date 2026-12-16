// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/react';
import { MemoryTab, MEMORY_EVENT } from '../MemoryTab';
import { invoke as mockInvoke, emitTauriEvent } from '../../../testUtils/mocks/tauri';

const START = [
  { id: 1, text: 'Prefers Turkish replies', source: 'voice', created_at: 1797379200, confirmed: true },
  { id: 2, text: 'Invoices go to Muhasebe', source: 'task', created_at: 1797379200, confirmed: false },
];
let rows = START.slice();

describe('MemoryTab', () => {
  beforeEach(() => {
    rows = START.slice();
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { id?: number; text?: string }) => {
      if (cmd === 'memory_list') return rows;
      if (cmd === 'memory_delete') {
        rows = rows.filter((r) => r.id !== args?.id);
        return true;
      }
      if (cmd === 'memory_add') {
        if (/şifre|password/i.test(args?.text ?? '')) throw 'PointHand never remembers passwords, codes, keys or card numbers.';
        rows = [...rows, { id: 3, text: args?.text ?? '', source: 'settings', created_at: 1797379300, confirmed: true }];
        return 3;
      }
      if (cmd === 'memory_reset') {
        rows = [];
        return undefined;
      }
      return true;
    });
  });

  it('lists confirmed memories and counts proposals waiting on a card', async () => {
    render(<MemoryTab />);
    const list = await screen.findByRole('list', { name: 'Memories' });
    await waitFor(() => expect(list.textContent).toContain('Prefers Turkish replies'));
    expect(list.textContent).not.toContain('Invoices');
    expect(screen.getByRole('status').textContent).toContain('1 proposal is waiting');
  });

  it('deletes, adds, refuses secrets and follows changes', async () => {
    render(<MemoryTab />);
    fireEvent.click(await screen.findByRole('button', { name: 'Delete “Prefers Turkish replies”' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('memory_delete', { id: 1 }));
    const input = screen.getByLabelText('New memory');
    fireEvent.change(input, { target: { value: 'Gmail şifrem 1234' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect((await screen.findByRole('alert')).textContent).toContain('never remembers passwords');
    fireEvent.change(input, { target: { value: 'Works at Noniux' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(screen.getByRole('list', { name: 'Memories' }).textContent).toContain('Works at Noniux'));
    rows = [];
    emitTauriEvent(MEMORY_EVENT, null);
    await waitFor(() => expect(screen.getByText('Nothing yet.')).toBeTruthy());
  });

  it('reset asks first', async () => {
    render(<MemoryTab />);
    fireEvent.click(await screen.findByRole('button', { name: 'Reset memory' }));
    const dialog = screen.getByRole('alertdialog', { name: 'Reset memory' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(mockInvoke).not.toHaveBeenCalledWith('memory_reset', undefined);
    fireEvent.click(screen.getByRole('button', { name: 'Reset memory' }));
    fireEvent.click(screen.getByRole('button', { name: 'Delete all' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('memory_reset', undefined));
  });

  it('edits a memory', async () => {
    render(<MemoryTab />);
    fireEvent.click(await screen.findByRole('button', { name: 'Edit “Prefers Turkish replies”' }));
    fireEvent.change(screen.getByLabelText('Edit memory'), { target: { value: 'Prefers English replies' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('memory_update', { id: 1, text: 'Prefers English replies' }),
    );
  });
});
