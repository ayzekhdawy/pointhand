// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { AllowedAppsEditor, appName } from '../AllowedAppsEditor';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';

function backend(open: string[] = ['notepad', 'slack']) {
  mockInvoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === 'get_allowed_apps') return { settings: { mode: 'all_except', apps: [] }, always_off: ['keepassxc', 'consent'] };
    if (cmd === 'list_open_apps') return open;
    if (cmd === 'set_allowed_apps') return (args as { settings: unknown }).settings;
    return undefined;
  });
}

describe('AllowedAppsEditor', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    backend();
  });

  it('folds names like the backend', () => {
    expect(appName('C:\\Apps\\Slack.EXE')).toBe('slack');
    expect(appName('  ')).toBe('');
  });

  it('allows every app by default and turns one off from the open apps', async () => {
    render(<AllowedAppsEditor />);
    expect(screen.getByRole('radio', { name: /every app/i })).toHaveProperty('checked', true);
    fireEvent.click(await screen.findByRole('button', { name: 'Turn off slack' }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_allowed_apps', { settings: { mode: 'all_except', apps: ['slack'] } }),
    );
    expect(await screen.findByRole('button', { name: 'Remove slack' })).toBeTruthy();
  });

  it('refuses to list an always-off app', async () => {
    render(<AllowedAppsEditor />);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('get_allowed_apps'));
    fireEvent.change(screen.getByRole('textbox', { name: /add an app to turn off/i }), { target: { value: 'KeePassXC.exe' } });
    fireEvent.click(screen.getByRole('button', { name: 'Turn off' }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/always off/);
    expect(mockInvoke).not.toHaveBeenCalledWith('set_allowed_apps', expect.anything());
  });

  it('switching to "only" starts from the open apps and reports back', async () => {
    let saved: unknown = null;
    render(<AllowedAppsEditor onSaved={(v) => (saved = v)} />);
    await screen.findByRole('button', { name: 'Turn off notepad' });
    fireEvent.click(screen.getByRole('radio', { name: /only the apps/i }));
    await waitFor(() => expect(saved).toEqual({ mode: 'only', apps: ['notepad', 'slack'] }));
    expect(screen.getByRole('textbox', { name: /add an allowed app/i })).toBeTruthy();
  });

  it('explains when no app is open to start "only" from', async () => {
    backend([]);
    render(<AllowedAppsEditor />);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('list_open_apps'));
    fireEvent.click(screen.getByRole('radio', { name: /only the apps/i }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/open the apps/i);
  });
});
