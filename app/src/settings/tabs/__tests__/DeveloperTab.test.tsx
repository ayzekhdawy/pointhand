// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { DeveloperTab, DEV_SWITCH_COPY } from '../DeveloperTab';
import { DEV_OFF, type DevMode } from '../../../hooks/useDevMode';
import { en } from '../../../i18n/en';

/** The switch copy as the English UI shows it. */
const COPY = DEV_SWITCH_COPY.map((s) => ({ ...s, title: en[s.title] }));

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;
let stored: DevMode;

describe('DeveloperTab', () => {
  beforeEach(() => {
    stored = DEV_OFF;
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { mode?: DevMode }) => {
      if (cmd === 'get_dev_mode') return stored;
      if (cmd === 'set_dev_mode') {
        const m = args!.mode!;
        stored = m.enabled ? m : DEV_OFF;
        return stored;
      }
      return undefined;
    });
  });

  it('is off by default with a warning and no relaxations shown', async () => {
    render(<DeveloperTab />);
    const master = (await screen.findByRole('switch', { name: 'Developer mode' })) as HTMLInputElement;
    await waitFor(() => expect(master.disabled).toBe(false));
    expect(master.checked).toBe(false);
    expect(screen.getByRole('note').textContent).toMatch(/loosens/);
    for (const s of COPY) expect(screen.queryByText(s.title)).toBeNull();
  });

  it('turning the master on reveals every switch, all off', async () => {
    render(<DeveloperTab />);
    const master = await screen.findByRole('switch', { name: 'Developer mode' });
    await waitFor(() => expect((master as HTMLInputElement).disabled).toBe(false));
    fireEvent.click(master);
    await waitFor(() => expect(screen.getByText(COPY[0].title)).toBeTruthy());
    expect(mockInvoke).toHaveBeenCalledWith('set_dev_mode', { mode: { ...DEV_OFF, enabled: true } });
    expect(DEV_SWITCH_COPY.map((s) => s.key)).not.toContain('sensitive_reads');
    for (const s of COPY) {
      const box = screen.getByRole('switch', { name: new RegExp(s.title.replace(/[()]/g, '.')) }) as HTMLInputElement;
      expect(box.checked).toBe(false);
    }
  });

  it.each(COPY.map((s) => [s.key, s.title] as const))('switch %s turns on and off', async (key, title) => {
    stored = { ...DEV_OFF, enabled: true };
    render(<DeveloperTab />);
    const box = (await screen.findByRole('switch', { name: new RegExp(title.replace(/[()]/g, '.')) })) as HTMLInputElement;
    fireEvent.click(box);
    await waitFor(() => expect(stored.switches[key]).toBe(true));
    expect(box.checked).toBe(true);
    const others = Object.entries(stored.switches).filter(([k, v]) => k !== key && v);
    expect(others).toEqual([]);
    fireEvent.click(box);
    await waitFor(() => expect(stored.switches[key]).toBe(false));
  });

  it('turning the master off restores every default at once', async () => {
    stored = { enabled: true, switches: { ...DEV_OFF.switches, allow_elevation: true, no_countdown: true } };
    render(<DeveloperTab />);
    await screen.findByText(COPY[0].title);
    fireEvent.click(screen.getByRole('switch', { name: 'Developer mode' }));
    await waitFor(() => expect(screen.queryByText(COPY[0].title)).toBeNull());
    expect(mockInvoke).toHaveBeenLastCalledWith('set_dev_mode', { mode: DEV_OFF });
    expect(stored).toEqual(DEV_OFF);
  });

  it('shows a save error', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'set_dev_mode') throw 'settings are busy';
      return DEV_OFF;
    });
    render(<DeveloperTab />);
    const master = await screen.findByRole('switch', { name: 'Developer mode' });
    await waitFor(() => expect((master as HTMLInputElement).disabled).toBe(false));
    fireEvent.click(master);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/busy/));
  });
});
