// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { StartupSection } from '../StartupSection';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';

describe('StartupSection', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'is_auto_start_enabled_command' ? false : undefined));
  });

  it('is off by default and turns on', async () => {
    render(<StartupSection />);
    const sw = screen.getByRole('switch', { name: /start pointhand when i sign in/i });
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('is_auto_start_enabled_command'));
    expect(sw.getAttribute('aria-checked')).toBe('false');
    fireEvent.click(sw);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('enable_auto_start_command'));
    await waitFor(() => expect(sw.getAttribute('aria-checked')).toBe('true'));
  });
});
