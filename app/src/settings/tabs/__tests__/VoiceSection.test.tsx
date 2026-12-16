// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { VoiceSection } from '../VoiceSection';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const mockInvoke = invoke as unknown as ReturnType<typeof vi.fn>;

describe('VoiceSection', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { settings?: unknown }) => {
      if (cmd === 'get_voice_settings') return { provider: 'gemini_live', max_fps: 1, input_device: null, output_device: null, disclosure_version: 1 };
      if (cmd === 'has_api_key') return false;
      if (cmd === 'set_voice_settings') return args?.settings;
      return undefined;
    });
  });

  it('switches provider and saves the key for that provider', async () => {
    render(<VoiceSection />);
    fireEvent.click(await screen.findByRole('radio', { name: /openai realtime/i }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', {
        settings: expect.objectContaining({ provider: 'openai_realtime' }),
      }),
    );
    const key = await screen.findByLabelText('OpenAI Realtime API key');
    fireEvent.change(key, { target: { value: 'k-123' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_api_key', { provider: 'openai', key: 'k-123' }));
  });

  it('changes the frame rate', async () => {
    render(<VoiceSection />);
    const slider = await screen.findByLabelText('Screen frames per second');
    fireEvent.change(slider, { target: { value: '0.4' } });
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', {
        settings: expect.objectContaining({ max_fps: 0.4 }),
      }),
    );
  });
});
