// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { FullAccessTab, type FullAccessStatus } from '../FullAccessTab';
import { en } from '../../../i18n/en';
import { tr } from '../../../i18n/tr';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;

function status(over: Partial<FullAccessStatus> = {}): FullAccessStatus {
  return {
    consented: false,
    copy_version: '1',
    enabled: false,
    status: 'off',
    addon_version: null,
    message: null,
    pairing_code: null,
    edition: 'direct',
    download_url: 'https://github.com/ayzekhdawy/pointhand/releases',
    winget: 'winget install PointHand.FullAccess',
    running: 0,
    ...over,
  };
}

function backend(initial: FullAccessStatus, after?: FullAccessStatus) {
  let current = initial;
  mockInvoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'fa_status') return current;
    if (after) current = after;
    return null;
  });
}

describe('FullAccessTab consent', () => {
  beforeEach(() => mockInvoke.mockReset());

  it('shows the explanation first, with the box unticked and the button disabled', async () => {
    backend(status());
    render(<FullAccessTab />);
    await waitFor(() => screen.getByText(en['fa.title']));
    expect(screen.getByText(en['fa.never.body'])).toBeTruthy();
    const box = screen.getByRole('checkbox') as HTMLInputElement;
    expect(box.checked).toBe(false);
    const turnOn = screen.getByText(en['fa.button.primary.direct']) as HTMLButtonElement;
    expect(turnOn.disabled).toBe(true);
    fireEvent.click(turnOn);
    expect(mockInvoke).not.toHaveBeenCalledWith('fa_consent');
    fireEvent.click(box);
    expect(turnOn.disabled).toBe(false);
    fireEvent.click(turnOn);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('fa_consent'));
  });

  it('Not now leaves without consenting', async () => {
    backend(status());
    render(<FullAccessTab />);
    await waitFor(() => screen.getByText(en['fa.button.secondary']));
    fireEvent.click(screen.getByText(en['fa.button.secondary']));
    expect(mockInvoke).not.toHaveBeenCalledWith('fa_consent');
    expect(screen.getByRole('switch').getAttribute('aria-checked')).toBe('false');
  });

  it('the store build offers the download page and the winget command, never an installer', async () => {
    backend(status({ edition: 'store' }));
    render(<FullAccessTab />);
    await waitFor(() => screen.getByText(en['fa.addon.note']));
    const copy = screen.getByText(en['fa.button.copy']) as HTMLButtonElement;
    expect(copy.disabled).toBe(true);
    fireEvent.click(screen.getByRole('checkbox'));
    expect(copy.disabled).toBe(false);
    fireEvent.click(screen.getByText(en['fa.button.primary.store']));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('open_url', { url: 'https://github.com/ayzekhdawy/pointhand/releases' }));
    expect(mockInvoke.mock.calls.map((c) => c[0])).not.toContain('install_addon');
  });
});

describe('FullAccessTab pairing and switch', () => {
  beforeEach(() => mockInvoke.mockReset());

  it('shows the pairing code and connects', async () => {
    backend(status({ consented: true, enabled: true, status: 'pairing', pairing_code: '042917' }), status({ consented: true, enabled: true, status: 'connected', addon_version: '0.2.0' }));
    render(<FullAccessTab />);
    await waitFor(() => expect(screen.getByTestId('fa-code').textContent).toBe('042917'));
    fireEvent.click(screen.getByText(en['fa.pair.connect']));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('fa_pair_confirm'));
    await waitFor(() => screen.getByText(en['fa.pair.done']));
    expect(screen.getByTestId('fa-status').textContent).toBe('Status: Connected · Add-on version: 0.2.0');
  });

  it('asks before stopping running commands when switched off', async () => {
    backend(status({ consented: true, enabled: true, status: 'connected', addon_version: '0.2.0', running: 2 }));
    render(<FullAccessTab />);
    await waitFor(() => screen.getByRole('switch'));
    fireEvent.click(screen.getByRole('switch'));
    expect(mockInvoke).not.toHaveBeenCalledWith('fa_disable');
    expect(screen.getByRole('alert').textContent).toMatch(/2 command/);
    fireEvent.click(screen.getByText(en['fa.extra.stopAndOff']));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('fa_disable'));
  });

  it('turning it back on shows the explanation again', async () => {
    backend(status({ consented: false, enabled: false, status: 'off' }));
    render(<FullAccessTab />);
    await waitFor(() => screen.getByText(en['fa.button.secondary']));
    fireEvent.click(screen.getByText(en['fa.button.secondary']));
    fireEvent.click(screen.getByRole('switch'));
    expect(screen.getByText(en['fa.consent.checkbox'])).toBeTruthy();
  });
});

describe('Full access copy', () => {
  const keys = Object.keys(en).filter((k) => k.startsWith('fa.'));

  it('every fa key exists in Turkish and English', () => {
    expect(keys.length).toBeGreaterThan(40);
    for (const k of keys) {
      expect((tr as Record<string, string>)[k], k).toBeTruthy();
    }
  });

  it('uses the approved wording', () => {
    expect(en['fa.consent.checkbox']).toBe('I have read the above. I allow PointHand to run commands on my PC, asking me before risky ones.');
    expect(tr['fa.consent.checkbox']).toBe("Yukarıdakileri okudum. PointHand'in, riskli komutlarda bana sorarak, bilgisayarımda komut çalıştırmasına izin veriyorum.");
    expect(tr['fa.button.secondary']).toBe('Şimdi değil');
    expect(en['fa.can.items'].split('\n')).toHaveLength(5);
  });
});

describe('FullAccessTab before the add-on is published', () => {
  beforeEach(() => mockInvoke.mockReset());

  it('says it is not ready and offers no download or winget command', async () => {
    backend(status({ addon_available: false }));
    render(<FullAccessTab />);
    await waitFor(() => screen.getByTestId('fa-unavailable'));
    expect(screen.getByText(en['fa.unavailable'])).toBeTruthy();
    expect(screen.queryByText(en['fa.button.copy'])).toBeNull();
    expect(screen.queryByRole('checkbox')).toBeNull();
  });

  it('keeps the full screen for an add-on that is already paired', async () => {
    backend(status({ addon_available: false, consented: true, enabled: true, status: 'connected', addon_version: '0.2.0' }));
    render(<FullAccessTab />);
    await waitFor(() => screen.getByTestId('fa-status'));
    expect(screen.queryByTestId('fa-unavailable')).toBeNull();
  });

  it('has the Turkish text', () => {
    expect(tr['fa.unavailable']).toContain('henüz hazır değil');
  });
});
