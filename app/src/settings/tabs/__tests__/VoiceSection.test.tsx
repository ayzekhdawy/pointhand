// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act, within } from '@testing-library/react';
import { VoiceSection } from '../VoiceSection';
import { emitTauriEvent, invoke as mockInvoke } from '../../../testUtils/mocks/tauri';


const MODELS = [
  { id: 'whisper-base', kind: 'stt', title: 'Speech recognition (Whisper base, faster)', license: 'MIT', size: 147883000, installed: false },
  { id: 'whisper-small', kind: 'stt', title: 'Speech recognition (Whisper small, more accurate)', license: 'MIT', size: 486212000, installed: true },
  { id: 'piper-runtime', kind: 'tts_runtime', title: 'Piper speech program', license: 'MIT (espeak-ng: GPL-3.0)', size: 22477236, installed: false },
  { id: 'voice-tr', kind: 'voice', title: 'Turkish voice (dfki, medium)', license: 'CC BY-NC-SA 4.0 (non-commercial)', size: 63206254, installed: false },
  { id: 'voice-en', kind: 'voice', title: 'English voice (LibriTTS-R, medium)', license: 'CC BY 4.0', size: 78601037, installed: false },
];

describe('VoiceSection', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { settings?: unknown }) => {
      if (cmd === 'get_voice_settings') return { provider: 'gemini_live', max_fps: 1, input_device: null, output_device: null, disclosure_version: 1 };
      if (cmd === 'has_api_key') return false;
      if (cmd === 'set_voice_settings') return args?.settings;
      if (cmd === 'voice_models') return MODELS;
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

  it('local mode needs no key and offers the models it needs, with size and licence', async () => {
    render(<VoiceSection />);
    fireEvent.click(await screen.findByRole('radio', { name: /local/i }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', {
        settings: expect.objectContaining({ provider: 'local' }),
      }),
    );
    expect(screen.queryByPlaceholderText('Paste key')).toBeNull();
    expect(screen.queryByLabelText('Screen frames per second')).toBeNull();
    expect(await screen.findByText('Turkish voice (dfki, medium)')).toBeTruthy();
    expect(screen.getByText(/CC BY-NC-SA 4\.0/)).toBeTruthy();
    expect(screen.queryByText('English voice (LibriTTS-R, medium)')).toBeNull();
    expect(within(screen.getByLabelText('Local voice models')).getByRole('status').textContent).toBe('Installed');
    fireEvent.click(screen.getByRole('button', { name: 'Download Piper speech program (22 MB)' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('voice_download_model', { id: 'piper-runtime' }));
    act(() => emitTauriEvent('pointhand://voice-models', { event: 'progress', id: 'piper-runtime', done: 11, total: 22 }));
    expect(await screen.findByText('50%')).toBeTruthy();
    act(() =>
      emitTauriEvent('pointhand://voice-models', {
        event: 'error',
        id: 'piper-runtime',
        message: 'download.part: SHA-256 mismatch, file deleted',
      }),
    );
    expect((await screen.findByRole('alert')).textContent).toMatch(/SHA-256 mismatch/);
  });

  it('switching the local language asks for the other voice', async () => {
    mockInvoke.mockImplementation(async (cmd: string, args?: { settings?: unknown }) => {
      if (cmd === 'get_voice_settings')
        return { provider: 'local', max_fps: 1, input_device: null, output_device: null, disclosure_version: 0, local: { stt_model: 'whisper-small', language: 'tr', ollama_model: 'qwen2.5:3b', vision_model: '' } };
      if (cmd === 'set_voice_settings') return args?.settings;
      if (cmd === 'voice_models') return MODELS;
      return undefined;
    });
    render(<VoiceSection />);
    fireEvent.change(await screen.findByLabelText('Local voice language'), { target: { value: 'en' } });
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', {
        settings: expect.objectContaining({ local: expect.objectContaining({ language: 'en' }) }),
      }),
    );
    expect(await screen.findByText('English voice (LibriTTS-R, medium)')).toBeTruthy();
    expect(screen.queryByText('Turkish voice (dfki, medium)')).toBeNull();
    expect(mockInvoke).not.toHaveBeenCalledWith('has_api_key', { provider: '' });
  });

  it('local mode can move background tasks to Ollama too', async () => {
    mockInvoke.mockImplementation(async (cmd: string, args?: { settings?: unknown }) => {
      if (cmd === 'get_voice_settings')
        return { provider: 'local', max_fps: 1, input_device: null, output_device: null, disclosure_version: 0, local: { stt_model: 'whisper-small', language: 'tr', ollama_model: 'qwen2.5:3b', vision_model: '' } };
      if (cmd === 'set_voice_settings') return args?.settings;
      if (cmd === 'voice_models') return MODELS;
      return undefined;
    });
    render(<VoiceSection />);
    fireEvent.click(await screen.findByRole('button', { name: 'Run background tasks on Ollama too' }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_role_providers', {
        settings: { background: { provider: 'ollama', model: 'qwen2.5:3b', base_url: '' } },
      }),
    );
    expect(await screen.findByText(/Background tasks now use Ollama/)).toBeTruthy();
  });

  it('saves the distant-voice filter', async () => {
    render(<VoiceSection />);
    const select = await screen.findByLabelText('Ignore distant voices');
    expect((select as HTMLSelectElement).value).toBe('normal');
    fireEvent.change(select, { target: { value: 'strict' } });
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', {
        settings: expect.objectContaining({ speaker_filter: 'strict' }),
      }),
    );
  });

  it('wake word is off and spoken stop on by default, and both are saved', async () => {
    render(<VoiceSection />);
    const wake = (await screen.findByLabelText('Wake word')) as HTMLInputElement;
    const stop = screen.getByLabelText('Spoken stop') as HTMLInputElement;
    expect(wake.checked).toBe(false);
    expect(stop.checked).toBe(true);
    fireEvent.click(wake);
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_voice_settings', {
        settings: expect.objectContaining({ wake_word: true, spoken_stop: true }),
      }),
    );
  });

  it('cloud profiles still offer the Whisper model dictation needs', async () => {
    render(<VoiceSection />);
    const block = await screen.findByLabelText('Dictation model');
    await waitFor(() => expect(block.textContent).toContain('Whisper small'));
    expect(block.textContent).toContain('Installed');
    expect(block.textContent).not.toContain('Piper');
    expect(screen.getByLabelText('Dictation language')).toBeTruthy();
  });

  it('shows free disk space and blocks a model that does not fit', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'get_voice_settings') return { provider: 'local', max_fps: 1, disclosure_version: 1 };
      if (cmd === 'voice_models')
        return { models: MODELS.map((m) => ({ ...m, needs: m.size + 64e6 })), free: 100e6 };
      if (cmd === 'ollama_model_info') return { name: 'qwen2.5:3b', installed: true, size: 1.9e9, free: 100e6, needs: 2.1e9 };
      return undefined;
    });
    render(<VoiceSection />);
    expect(await screen.findByText('100 MB free on this disk')).toBeTruthy();
    // piper-runtime (22 MB + room) fits; the Turkish voice (63 MB + room) does not.
    expect(await screen.findByRole('button', { name: /Download Piper speech program/ })).toBeTruthy();
    expect(screen.getAllByText('Not enough disk space').length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: /Download Turkish voice/ })).toBeNull();
    expect(await screen.findByText('Ollama: qwen2.5:3b')).toBeTruthy();
  });
});
