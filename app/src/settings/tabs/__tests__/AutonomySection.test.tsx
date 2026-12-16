// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { AutonomySection } from '../AutonomySection';
import { toAutonomy, FLUID, CAREFUL } from '../../../hooks/useAutonomy';

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;

describe('AutonomySection', () => {
  let stored: unknown;
  beforeEach(() => {
    stored = undefined;
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { autonomy?: unknown }) => {
      if (cmd === 'get_autonomy') return stored;
      if (cmd === 'set_autonomy') {
        stored = args!.autonomy;
        return stored;
      }
      return undefined;
    });
  });

  it('defaults to Fluid, also when the app has nothing saved', async () => {
    render(<AutonomySection />);
    const fluid = screen.getByLabelText(/Fluid/) as HTMLInputElement;
    await waitFor(() => expect(fluid.disabled).toBe(false));
    expect(fluid.checked).toBe(true);
    expect(screen.getByText(/paying or banking/)).toBeTruthy();
  });

  it('switches to Careful and back', async () => {
    render(<AutonomySection />);
    const careful = screen.getByLabelText(/Careful/) as HTMLInputElement;
    await waitFor(() => expect(careful.disabled).toBe(false));
    fireEvent.click(careful);
    await waitFor(() => expect(careful.checked).toBe(true));
    expect(mockInvoke).toHaveBeenCalledWith('set_autonomy', { autonomy: { mode: 'careful' } });
    fireEvent.click(screen.getByLabelText(/Fluid/));
    await waitFor(() => expect(stored).toEqual({ mode: 'fluid' }));
  });

  it('shows a saved Careful choice', async () => {
    stored = { mode: 'careful' };
    render(<AutonomySection />);
    await waitFor(() => expect((screen.getByLabelText(/Careful/) as HTMLInputElement).checked).toBe(true));
  });

  it('reads only well-formed values', () => {
    expect(toAutonomy(undefined)).toEqual(FLUID);
    expect(toAutonomy({ mode: 'careful' })).toEqual(CAREFUL);
    expect(toAutonomy({ mode: 'yolo' })).toEqual(FLUID);
  });

  it('always-ask switches are saved and kept when the mode changes', async () => {
    render(<AutonomySection />);
    const box = (await screen.findByLabelText(/Sending messages/)) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    fireEvent.click(box);
    await waitFor(() => expect(stored).toEqual({ mode: 'fluid', always_ask: { messages: true } }));
    fireEvent.click(screen.getByLabelText(/Careful/));
    await waitFor(() => expect(stored).toEqual({ mode: 'careful', always_ask: { messages: true } }));
    expect(screen.queryByLabelText(/Sending messages/)).toBeNull();
    fireEvent.click(screen.getByLabelText(/Fluid/));
    expect(((await screen.findByLabelText(/Sending messages/)) as HTMLInputElement).checked).toBe(true);
  });

  it('reads only known switches', () => {
    expect(toAutonomy({ mode: 'fluid', always_ask: { shell: true, bogus: true, delete: 'yes' } })).toEqual({
      mode: 'fluid',
      always_ask: { shell: true },
    });
  });
});
