// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { HotkeysSection } from '../HotkeysSection';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';

describe('HotkeysSection', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'get_hotkeys') return { double_ctrl: true, shortcut: null };
      if (cmd === 'set_hotkeys') {
        const h = (args as { hotkeys: { double_ctrl: boolean; shortcut: string | null } }).hotkeys;
        if (!h.double_ctrl && !h.shortcut) throw 'Keep at least one way to call PointHand';
        return h;
      }
      return undefined;
    });
  });

  it('defaults to double-tap Ctrl and adds Win+Shift+Space', async () => {
    render(<HotkeysSection />);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('get_hotkeys'));
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.getByRole('switch', { name: /double-tap ctrl/i }).getAttribute('aria-checked')).toBe('true');
    fireEvent.change(screen.getByRole('combobox', { name: 'Extra shortcut' }), { target: { value: 'win+shift+space' } });
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_hotkeys', { hotkeys: { double_ctrl: true, shortcut: 'win+shift+space' } }),
    );
  });

  it('warns that Ctrl+Space can clash with input methods', async () => {
    render(<HotkeysSection />);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('get_hotkeys'));
    await new Promise((r) => setTimeout(r, 0));
    fireEvent.change(screen.getByRole('combobox', { name: 'Extra shortcut' }), { target: { value: 'ctrl+space' } });
    expect((await screen.findByRole('note')).textContent).toMatch(/input method/i);
  });

  it('keeps one way in', async () => {
    render(<HotkeysSection />);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('get_hotkeys'));
    expect(screen.getByText(/pick another shortcut first/i)).toBeTruthy();
    fireEvent.click(screen.getByRole('switch', { name: /double-tap ctrl/i }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/at least one/i);
  });
});
