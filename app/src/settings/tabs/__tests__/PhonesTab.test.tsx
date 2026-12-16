// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { PhonesTab, type PhoneStatus } from '../PhonesTab';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;

const base: PhoneStatus = {
  adb: null,
  own_copy: false,
  devices: [],
  error: null,
  manina: null,
  blocked_packages: [],
  can_download: true,
  platform_tools_url:
    'https://dl.google.com/android/repository/platform-tools-latest-windows.zip',
  platform_tools_terms:
    'https://developer.android.com/studio/releases/platform-tools',
};

function withStatus(status: PhoneStatus) {
  mockInvoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'phone_status') return status;
    if (cmd === 'phone_download_platform_tools')
      return {
        ...status,
        adb: 'C:\\L\\PointHand\\platform-tools\\adb.exe',
        own_copy: true,
      };
    if (cmd === 'phone_view_frame')
      return { png_base64: 'iVBORw0KGgo=', width: 108, height: 240 };
    if (cmd === 'set_phone_blocked_packages') return ['com.instagram.android'];
    if (cmd === 'phone_pair') return 'Successfully paired';
    return null;
  });
}

describe('PhonesTab', () => {
  beforeEach(() => mockInvoke.mockReset());

  it("downloads platform-tools only after Google's terms are accepted", async () => {
    withStatus(base);
    render(<PhonesTab />);
    const button = await screen.findByText('Download platform-tools');
    expect((button as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText(base.platform_tools_terms)).toBeTruthy();
    fireEvent.click(screen.getByRole('checkbox'));
    expect((button as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(button);
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('phone_download_platform_tools', {
        acceptedTerms: true,
      }),
    );
  });

  it('offers no download in the Store edition', async () => {
    withStatus({ ...base, can_download: false });
    render(<PhonesTab />);
    await screen.findByText(
      /install Android SDK Platform-Tools from Google yourself/i,
    );
    expect(screen.queryByText('Download platform-tools')).toBeNull();
  });

  it('lists phones with what to do next and shows a live view', async () => {
    withStatus({
      ...base,
      adb: 'C:\\adb.exe',
      devices: [
        {
          serial: 'FAKE0001',
          name: 'Fake Phone',
          state: 'device',
          ready: true,
          wireless: false,
        },
        {
          serial: 'ABC',
          name: 'ABC',
          state: 'unauthorized',
          ready: false,
          wireless: false,
        },
      ],
    });
    render(<PhonesTab />);
    await screen.findByText(/Fake Phone/);
    expect(screen.getByText('Unlock the phone and tap Allow')).toBeTruthy();
    fireEvent.click(screen.getByText('Show the screen'));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('phone_view_frame', {
        serial: 'FAKE0001',
      }),
    );
    expect(await screen.findByAltText('Live view of Fake Phone')).toBeTruthy();
  });

  it('pairs over Wireless debugging and saves blocked apps', async () => {
    withStatus({ ...base, adb: 'C:\\adb.exe' });
    render(<PhonesTab />);
    fireEvent.change(
      await screen.findByLabelText('Pairing address (host:port)'),
      { target: { value: '192.168.1.20:37099' } },
    );
    fireEvent.change(screen.getByLabelText('Six-digit code'), {
      target: { value: '123456' },
    });
    fireEvent.click(screen.getByText('Pair'));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('phone_pair', {
        hostPort: '192.168.1.20:37099',
        code: '123456',
      }),
    );
    fireEvent.change(screen.getByLabelText('Apps PointHand must not touch'), {
      target: { value: 'com.instagram.android\n\n' },
    });
    fireEvent.click(screen.getByText('Save'));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_phone_blocked_packages', {
        packages: ['com.instagram.android'],
      }),
    );
  });

  it('says Manina is optional and separate', async () => {
    withStatus(base);
    render(<PhonesTab />);
    expect(
      await screen.findByText(/PointHand does not include it/),
    ).toBeTruthy();
  });
});
