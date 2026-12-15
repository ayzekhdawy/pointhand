// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { AgentTab, formatStreamMetrics } from '../AgentTab';
import type { RawAppConfig } from '../../types';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;

function config(provider: string): RawAppConfig {
  return { agent: { provider, model: 'm', base_url: 'https://example.invalid' } } as unknown as RawAppConfig;
}

function renderTab(provider = 'openai') {
  return render(<AgentTab config={config(provider)} resyncToken={0} onSaved={() => {}} />);
}

function keyInput(): HTMLInputElement {
  return document.querySelector('input[type="password"]') as HTMLInputElement;
}

describe('AgentTab API key', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
  });

  it('shows that a key is saved without reading it', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'has_api_key' ? true : undefined));
    renderTab();
    await waitFor(() => expect(keyInput().placeholder).toMatch(/Saved/));
    expect(keyInput().value).toBe('');
    expect(mockInvoke).toHaveBeenCalledWith('has_api_key', { provider: 'openai' });
    expect(screen.getByText(/Windows Credential Manager/)).toBeTruthy();
  });

  it('stores a typed key in Credential Manager and clears the field', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'has_api_key' ? false : undefined));
    renderTab('anthropic');
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('has_api_key', { provider: 'anthropic' }));
    fireEvent.change(keyInput(), { target: { value: 'sk-ant-1' } });
    fireEvent.blur(keyInput());
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_api_key', { provider: 'anthropic', key: 'sk-ant-1' }));
    await waitFor(() => expect(keyInput().value).toBe(''));
    expect(mockInvoke).not.toHaveBeenCalledWith('set_setting', expect.anything());
  });

  it('never saves an empty field over a saved key', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'has_api_key' ? true : undefined));
    renderTab();
    await waitFor(() => expect(keyInput().placeholder).toMatch(/Saved/));
    fireEvent.blur(keyInput());
    expect(mockInvoke).not.toHaveBeenCalledWith('set_api_key', expect.anything());
  });

  it('removes a saved key', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'has_api_key' ? true : undefined));
    renderTab();
    const button = await screen.findByRole('button', { name: 'Remove saved key' });
    fireEvent.click(button);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('clear_api_key', { provider: 'openai' }));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Remove saved key' })).toBeNull());
  });

  it('keeps the key field away for local models', () => {
    renderTab('ollama');
    expect(keyInput()).toBeNull();
    expect(mockInvoke).not.toHaveBeenCalledWith('has_api_key', expect.anything());
  });

  it('keeps a typed key when saving fails', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'has_api_key') throw new Error('no store');
      if (cmd === 'set_api_key') throw new Error('locked');
      return undefined;
    });
    renderTab();
    fireEvent.change(keyInput(), { target: { value: 'sk-9' } });
    fireEvent.blur(keyInput());
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_api_key', { provider: 'openai', key: 'sk-9' }));
    expect(keyInput().value).toBe('sk-9');
  });

  it('saves how many tasks can run at once', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'get_settings' ? { agent_max_workers: '3' } : false));
    renderTab('ollama');
    const select = (await screen.findByLabelText('Tasks that can run at once')) as HTMLSelectElement;
    await waitFor(() => expect(select.value).toBe('3'));
    fireEvent.change(select, { target: { value: '1' } });
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_setting', { key: 'agent_max_workers', value: '1' }));
  });

  it('turns automatic resume after a takeover off and on', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'get_settings' ? { agent_auto_resume: 'false' } : undefined));
    renderTab('ollama');
    const toggle = await screen.findByRole('switch', { name: 'Continue by itself when I stop using the mouse' });
    await waitFor(() => expect(toggle.getAttribute('aria-checked')).toBe('false'));
    fireEvent.click(toggle);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_setting', { key: 'agent_auto_resume', value: 'true' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_auto_resume', { enabled: true }));
    expect(toggle.getAttribute('aria-checked')).toBe('true');
  });

  it('turns the live screen on with its size and shows metrics', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'get_settings') return { live_stream_long_edge: '1024' };
      if (cmd === 'get_live_stream') return { running: true, metrics: { frames_per_min: 12, bytes_per_min: 348160, median_latency_ms: 85, last_encode_ms: 20 } };
      return undefined;
    });
    renderTab('ollama');
    const toggle = await screen.findByRole('switch', { name: 'Watch the screen while tasks run' });
    expect(toggle.getAttribute('aria-checked')).toBe('false');
    await waitFor(() => expect((screen.getByLabelText('Frame size (long edge)') as HTMLSelectElement).value).toBe('1024'));
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_live_stream', { settings: { enabled: true, long_edge: 1024, debug_recording: false } }),
    );
    expect(mockInvoke).toHaveBeenCalledWith('set_setting', { key: 'live_stream', value: 'true' });
    expect(await screen.findByText(/12 frames · 340 KB in the last minute · median 85 ms/)).toBeTruthy();
  });

  it('debug recording is off by default and saved when turned on', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'get_settings' ? {} : undefined));
    renderTab('ollama');
    const rec = await screen.findByRole('switch', { name: 'Debug recording (saves frames to disk)' });
    expect(rec.getAttribute('aria-checked')).toBe('false');
    fireEvent.click(rec);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_setting', { key: 'live_stream_debug', value: 'true' }));
    expect(formatStreamMetrics(null)).toMatch(/Not running/);
  });
});

