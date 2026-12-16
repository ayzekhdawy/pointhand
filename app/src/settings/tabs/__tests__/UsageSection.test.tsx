// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import { UsageSection, USAGE_EVENT, formatMinutes, formatMoney, type UsageSummary } from '../UsageSection';
import { invoke as mockInvoke, emitTauriEvent } from '../../../testUtils/mocks/tauri';

const zero = { audio_in_secs: 0, audio_out_secs: 0, frames: 0, prompt_tokens: 0, completion_tokens: 0 };

function summary(over: Partial<UsageSummary> = {}): UsageSummary {
  return {
    session: { provider: 'gemini_live', counters: { ...zero, audio_in_secs: 90, audio_out_secs: 30, frames: 12 }, cost: 0.0216 },
    month: '2026-12',
    rows: [
      { provider: 'gemini_live', counters: { ...zero, audio_in_secs: 600, frames: 40, prompt_tokens: 1200 }, cost: 1.25 },
      { provider: 'local', counters: { ...zero, audio_in_secs: 300 }, cost: 0 },
    ],
    month_total: 1.25,
    cap: 0,
    currency: 'USD',
    taken: '2026-12-16',
    prices_path: 'C:/x/voice-prices.toml',
    prices_error: null,
    ...over,
  };
}

describe('UsageSection', () => {
  let current: UsageSummary;
  beforeEach(() => {
    current = summary();
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { monthlyCap?: number }) => {
      if (cmd === 'usage_summary') return current;
      if (cmd === 'set_usage_cap') return args?.monthlyCap ?? 0;
      return undefined;
    });
  });

  it('shows the session and the month with costs and the price date', async () => {
    render(<UsageSection />);
    expect(await screen.findByText('This session')).toBeTruthy();
    expect(screen.getByText('1.5 min in · 30 s out · 12 frames')).toBeTruthy();
    expect(screen.getByText('≈ 0.022 USD')).toBeTruthy();
    expect(screen.getByText('Gemini Live')).toBeTruthy();
    expect(screen.getByText('10.0 min in · 0 s out · 40 frames · 1,200 tokens')).toBeTruthy();
    expect(screen.getByText(/defaults taken 2026-12-16/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Edit price table' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('reveal_price_table'));
  });

  it('saves the monthly cap and refuses nonsense', async () => {
    render(<UsageSection />);
    const box = (await screen.findByLabelText('Monthly cap')) as HTMLInputElement;
    fireEvent.change(box, { target: { value: '5,5' } });
    fireEvent.blur(box);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_usage_cap', { monthlyCap: 5.5 }));
    fireEvent.change(box, { target: { value: 'lots' } });
    fireEvent.blur(box);
    expect(await screen.findByText(/must be a number/)).toBeTruthy();
  });

  it('says when the cap is reached and when the table is broken, and refreshes on usage events', async () => {
    current = summary({ cap: 1, prices_error: 'taken must be a date like 2026-12-16' });
    render(<UsageSection />);
    expect(await screen.findByText('The monthly cap is reached.')).toBeTruthy();
    expect(screen.getByText(/price table has a mistake/)).toBeTruthy();
    current = summary({ session: null, rows: [], month_total: 0 });
    await act(async () => {
      emitTauriEvent(USAGE_EVENT, { reached: false });
    });
    expect(await screen.findByText('Nothing yet this month.')).toBeTruthy();
    expect(screen.queryByText('The monthly cap is reached.')).toBeNull();
  });

  it('formats minutes and money', () => {
    expect(formatMinutes(42.4)).toBe('42 s');
    expect(formatMinutes(150)).toBe('2.5 min');
    expect(formatMoney(0, 'USD')).toBe('0.00 USD');
    expect(formatMoney(0.0049, 'USD')).toBe('0.005 USD');
    expect(formatMoney(12.345, 'EUR')).toBe('12.35 EUR');
  });
});
