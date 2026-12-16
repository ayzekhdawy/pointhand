// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { ProfilesSection, detectProfile, profileChanges, type ProfileState } from '../ProfilesSection';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';
import type { RawAppConfig } from '../../types';

function config(agent: Record<string, unknown> = {}): RawAppConfig {
  return { agent: { provider: 'openai', model: 'm', base_url: '', speed: 'balanced', ...agent } } as unknown as RawAppConfig;
}

const base: ProfileState = {
  agentProvider: 'openai',
  speed: 'balanced',
  voiceProvider: 'gemini_live',
  maxFps: 1,
  background: { provider: '', model: '', base_url: '' },
  ollamaModel: 'qwen2.5:3b',
};

describe('profile detection', () => {
  it('recognises each profile and falls back to custom', () => {
    expect(detectProfile(base)).toBe('balanced');
    expect(detectProfile({ ...base, speed: 'fast', voiceProvider: 'openai_realtime' })).toBe('fast');
    expect(detectProfile({ ...base, speed: 'fast' })).toBe('custom');
    expect(detectProfile({ ...base, maxFps: 2 })).toBe('custom');
    expect(detectProfile({ ...base, voiceProvider: 'openai_realtime' })).toBe('custom');
    const local = { ...base, voiceProvider: 'local', agentProvider: 'ollama', background: { provider: 'ollama', model: 'q', base_url: '' } };
    expect(detectProfile(local)).toBe('local');
    expect(detectProfile({ ...local, agentProvider: 'openai' })).toBe('custom');
  });

  it('lists only what would change', () => {
    expect(profileChanges('balanced', base)).toEqual([]);
    expect(profileChanges('fast', base)).toEqual(['Voice assistant: OpenAI Realtime (uses your OpenAI key)', 'Model speed: Fast']);
    expect(profileChanges('local', base)).toEqual([
      'Voice assistant: Local (on this PC)',
      'Agent provider: Ollama with qwen2.5:3b',
      'Background tasks: Ollama with qwen2.5:3b',
    ]);
    expect(profileChanges('custom', base)).toEqual([]);
  });
});

describe('ProfilesSection', () => {
  let voice: Record<string, unknown>;
  beforeEach(() => {
    voice = { provider: 'gemini_live', max_fps: 1, local: { ollama_model: 'qwen2.5:3b' } };
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'get_voice_settings') return voice;
      if (cmd === 'get_role_providers') return { background: { provider: '', model: '', base_url: '' } };
      if (cmd === 'set_voice_settings') return (voice = args?.settings as Record<string, unknown>);
      if (cmd === 'set_role_providers') return args?.settings;
      if (cmd === 'set_config_field') return config({ [args?.key as string]: args?.value });
      return undefined;
    });
  });

  it('shows the current profile and saves nothing until Apply', async () => {
    render(<ProfilesSection config={config()} onSaved={() => {}} />);
    await waitFor(() => expect((screen.getByRole('radio', { name: 'Balanced' }) as HTMLInputElement).checked).toBe(true));
    fireEvent.click(screen.getByRole('radio', { name: 'Local' }));
    const box = screen.getByLabelText('Profile changes');
    expect(box.textContent).toContain('Agent provider: Ollama with qwen2.5:3b');
    expect(mockInvoke.mock.calls.some(([c]) => String(c).startsWith('set_'))).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByLabelText('Profile changes')).toBeNull();
  });

  it('applies Local to voice, background tasks and the Agent provider', async () => {
    let saved: RawAppConfig | null = null;
    render(<ProfilesSection config={config()} onSaved={(n) => (saved = n)} />);
    await waitFor(() => expect((screen.getByRole('radio', { name: 'Local' }) as HTMLInputElement).disabled).toBe(false));
    fireEvent.click(screen.getByRole('radio', { name: 'Local' }));
    fireEvent.click(screen.getByRole('button', { name: 'Apply' }));
    await screen.findByText('Local profile applied.');
    expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', { settings: expect.objectContaining({ provider: 'local' }) });
    expect(mockInvoke).toHaveBeenCalledWith('set_role_providers', {
      settings: { background: { provider: 'ollama', model: 'qwen2.5:3b', base_url: 'http://127.0.0.1:11434' } },
    });
    expect(mockInvoke).toHaveBeenCalledWith('set_config_field', { section: 'agent', key: 'provider', value: 'ollama' });
    expect(saved).not.toBeNull();
  });

  it('applies Fast: OpenAI Realtime and fast model speed', async () => {
    render(<ProfilesSection config={config()} onSaved={() => {}} />);
    await waitFor(() => expect((screen.getByRole('radio', { name: 'Fast' }) as HTMLInputElement).disabled).toBe(false));
    fireEvent.click(screen.getByRole('radio', { name: 'Fast' }));
    fireEvent.click(screen.getByRole('button', { name: 'Apply' }));
    await screen.findByText('Fast profile applied.');
    expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', {
      settings: expect.objectContaining({ provider: 'openai_realtime', max_fps: 1 }),
    });
    expect(mockInvoke).toHaveBeenCalledWith('set_config_field', { section: 'agent', key: 'speed', value: 'fast' });
  });
});
