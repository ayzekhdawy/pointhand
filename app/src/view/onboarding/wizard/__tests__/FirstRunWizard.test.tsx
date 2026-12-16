// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import { FirstRunWizard } from '../FirstRunWizard';
import { levelOf } from '../MicStep';
import { TRY_IT_GOAL } from '../ConnectStep';
import { invoke as mockInvoke } from '../../../../testUtils/mocks/tauri';

const calls = () => mockInvoke.mock.calls.map((c) => c[0]);

function backend(over: Record<string, (args?: Record<string, unknown>) => unknown> = {}) {
  mockInvoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (over[cmd]) return over[cmd](args);
    switch (cmd) {
      case 'get_config':
        return { agent: { provider: 'openai', speed: 'balanced' } };
      case 'get_voice_settings':
        return { provider: 'gemini_live', max_fps: 1, local: { ollama_model: 'qwen2.5:3b' } };
      case 'has_api_key':
        return false;
      case 'set_voice_settings':
        return (args as { settings: unknown }).settings;
      case 'set_role_providers':
        return (args as { settings: unknown }).settings;
      case 'get_allowed_apps':
        return { settings: { mode: 'all_except', apps: [] }, always_off: [] };
      case 'list_open_apps':
        return [];
      default:
        return undefined;
    }
  });
}

async function toStep(n: number) {
  fireEvent.click(screen.getByRole('button', { name: /get started/i }));
  for (let i = 1; i < n; i++) {
    fireEvent.click(screen.getByRole('button', { name: 'Skip' }));
  }
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0));
  });
}

describe('FirstRunWizard', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    backend();
  });

  it('starts at Welcome and moves to "Choose how it thinks" without finishing', async () => {
    render(<FirstRunWizard onComplete={vi.fn()} />);
    expect(screen.getByText('Before you dive in')).toBeTruthy();
    await toStep(1);
    expect(screen.getByRole('heading', { name: 'Choose how it thinks' })).toBeTruthy();
    expect(calls()).not.toContain('finish_onboarding');
    expect(screen.getByRole('radio', { name: /balanced/i })).toHaveProperty('checked', true);
  });

  it('tests a pasted key and saves it with the profile on Next', async () => {
    backend({ test_api_key: () => 'The key works.' });
    render(<FirstRunWizard onComplete={vi.fn()} />);
    await toStep(1);
    fireEvent.change(screen.getByLabelText('API key'), { target: { value: 'pasted-key' } });
    fireEvent.click(screen.getByRole('button', { name: 'Test' }));
    expect((await screen.findByRole('status')).textContent).toMatch(/works/);
    expect(mockInvoke).toHaveBeenCalledWith('test_api_key', { provider: 'google', key: 'pasted-key' });
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    await screen.findByRole('heading', { name: 'Microphone' });
    expect(mockInvoke).toHaveBeenCalledWith('set_api_key', { provider: 'google', key: 'pasted-key' });
    expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', expect.objectContaining({ settings: expect.objectContaining({ provider: 'gemini_live' }) }));
  });

  it('offers to install Ollama for Local when it is not running', async () => {
    backend({ ollama_status: () => ({ running: false }), local_model_advice: () => ({ memory_gb: 16, recommended: 'qwen2.5:3b' }) });
    render(<FirstRunWizard onComplete={vi.fn()} />);
    await toStep(1);
    fireEvent.click(screen.getByRole('radio', { name: 'Local' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Install Ollama' }));
    expect(mockInvoke).toHaveBeenCalledWith('open_url', { url: 'https://ollama.com/download' });
  });

  it('reuses the allowed-apps editor', async () => {
    render(<FirstRunWizard onComplete={vi.fn()} />);
    await toStep(3);
    expect(screen.getByRole('heading', { name: 'Allowed apps' })).toBeTruthy();
    expect(screen.getByRole('radio', { name: /every app/i })).toBeTruthy();
  });

  it('tries Notepad and finishes', async () => {
    const done = vi.fn();
    render(<FirstRunWizard onComplete={done} />);
    await toStep(4);
    fireEvent.click(screen.getByRole('button', { name: /try it in notepad/i }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('delegate_task', { goal: TRY_IT_GOAL }));
    expect(screen.getByText(/Fluid mode/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Finish' }));
    await waitFor(() => expect(done).toHaveBeenCalled());
    expect(calls()).toContain('finish_onboarding');
  });

  it('measures microphone level from samples', () => {
    expect(levelOf(new Uint8Array([128, 128, 128]))).toBe(0);
    expect(levelOf(new Uint8Array([255, 0, 255, 0]))).toBe(1);
    expect(levelOf(new Uint8Array([]))).toBe(0);
  });
});
