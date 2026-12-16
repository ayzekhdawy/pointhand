// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { BorderlessCaptureSection } from '../BorderlessCaptureSection';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';

function setup(status: { store: boolean; asked: boolean }, answer = 'allowed') {
  mockInvoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'borderless_capture_status') return status;
    if (cmd === 'borderless_capture_answer') return answer;
    return undefined;
  });
}

describe('BorderlessCaptureSection', () => {
  beforeEach(() => mockInvoke.mockReset());

  it('is hidden outside the Store build', async () => {
    setup({ store: false, asked: false });
    const { container } = render(<BorderlessCaptureSection />);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('borderless_capture_status'));
    expect(container.textContent).toBe('');
  });

  it('is hidden once the user has answered', async () => {
    setup({ store: true, asked: true });
    const { container } = render(<BorderlessCaptureSection />);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('borderless_capture_status'));
    expect(container.textContent).toBe('');
  });

  it('asks once in the Store build and sends the answer', async () => {
    setup({ store: true, asked: false });
    render(<BorderlessCaptureSection />);
    fireEvent.click(await screen.findByRole('button', { name: /allow without border/i }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('borderless_capture_answer', { allow: true }));
    await screen.findByText(/without the yellow border/i);
  });

  it('keeps the border when the user declines', async () => {
    setup({ store: true, asked: false });
    render(<BorderlessCaptureSection />);
    fireEvent.click(await screen.findByRole('button', { name: /keep the border/i }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('borderless_capture_answer', { allow: false }));
    await screen.findByText(/border stays/i);
  });
});
