// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { HelpSection, REPORT_URL } from '../HelpSection';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';

describe('HelpSection', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async () => undefined);
  });

  it('opens the AI response report form', async () => {
    render(<HelpSection />);
    fireEvent.click(screen.getByRole('button', { name: /report a problem with an ai response/i }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('open_url', { url: REPORT_URL }));
    expect(REPORT_URL.startsWith('https://')).toBe(true);
  });

  it('asks before preparing to uninstall', async () => {
    render(<HelpSection />);
    fireEvent.click(screen.getByRole('button', { name: /prepare to uninstall/i }));
    expect(mockInvoke).not.toHaveBeenCalledWith('prepare_uninstall');
    fireEvent.click(screen.getByRole('button', { name: /cancel/i }));
    expect(mockInvoke).not.toHaveBeenCalledWith('prepare_uninstall');
    fireEvent.click(screen.getByRole('button', { name: /prepare to uninstall/i }));
    fireEvent.click(screen.getByRole('button', { name: /remove and continue/i }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('prepare_uninstall'));
    await screen.findByText(/you can now uninstall pointhand/i);
  });

  it('shows what could not be removed', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'prepare_uninstall') throw 'Could not remove: stored secret api_key_openai';
      return undefined;
    });
    render(<HelpSection />);
    fireEvent.click(screen.getByRole('button', { name: /prepare to uninstall/i }));
    fireEvent.click(screen.getByRole('button', { name: /remove and continue/i }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/could not remove/i);
  });
});
