// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import { UpdatesSection, UPDATE_EVENT, type UpdateStatus } from '../UpdatesSection';
import { invoke as mockInvoke, emitTauriEvent } from '../../../testUtils/mocks/tauri';

const base: UpdateStatus = { channel: 'direct', configured: true, available: null, notes: null, busy: false };

describe('UpdatesSection', () => {
  let next: UpdateStatus;
  beforeEach(() => {
    next = base;
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'update_check') return next;
      if (cmd === 'update_install') throw 'A task is still running. PointHand updates after it finishes.';
      return undefined;
    });
  });

  it('says up to date after a check', async () => {
    render(<UpdatesSection />);
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText('PointHand is up to date.')).toBeTruthy();
  });

  it('offers Update and restart, and shows why it waits', async () => {
    next = { ...base, available: '0.3.0', notes: 'Faster voice.' };
    render(<UpdatesSection />);
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText('PointHand 0.3.0 is ready.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Update and restart' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('update_install'));
    expect((await screen.findByRole('alert')).textContent).toMatch(/task is still running/);
  });

  it('disables updating while a task runs (event from the background check)', async () => {
    render(<UpdatesSection />);
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
      emitTauriEvent(UPDATE_EVENT, { ...base, available: '0.3.0', busy: true });
    });
    expect((screen.getByRole('button', { name: 'Update and restart' }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText(/Updating waits until it finishes/)).toBeTruthy();
  });

  it('explains builds that do not update themselves', async () => {
    next = { ...base, configured: false };
    render(<UpdatesSection />);
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText(/does not update itself/)).toBeTruthy();
    await act(async () => {
      emitTauriEvent(UPDATE_EVENT, { ...base, channel: 'store' });
    });
    expect(screen.getByText(/Microsoft Store keeps this copy/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Check for updates' })).toBeNull();
  });
});
