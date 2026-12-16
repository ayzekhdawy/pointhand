// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { VoiceButton, VoiceNoticeSlotContext } from '../VoiceButton';
import type { VoiceStatus } from '../../hooks/useVoice';

const status: VoiceStatus = {
  state: { state: 'off' },
  provider: 'openai_realtime',
  provider_name: 'OpenAI Realtime',
  disclosed: false,
  has_key: true,
  installed: true,
};

describe('VoiceButton', () => {
  it('shows the disclosure naming the provider before the first start', async () => {
    const start = vi.fn().mockResolvedValueOnce('disclosure').mockResolvedValueOnce('started');
    const accept = vi.fn().mockResolvedValue(undefined);
    render(
      <VoiceButton status={status} state={{ state: 'off' }} start={start} stop={vi.fn()} acceptDisclosure={accept} />,
    );
    fireEvent.click(screen.getByRole('button', { name: /talk to pointhand/i }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog.textContent).toContain('OpenAI Realtime');
    fireEvent.click(screen.getByRole('button', { name: /agree and start/i }));
    await waitFor(() => expect(start).toHaveBeenCalledTimes(2));
    expect(accept).toHaveBeenCalledOnce();
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('shows its notice inside the ask bar slot, not above the bar', async () => {
    const slot = document.createElement('div');
    document.body.appendChild(slot);
    const start = vi.fn().mockResolvedValue('disclosure');
    render(
      <VoiceNoticeSlotContext value={slot}>
        <VoiceButton status={status} state={{ state: 'off' }} start={start} stop={vi.fn()} acceptDisclosure={vi.fn()} />
      </VoiceNoticeSlotContext>,
    );
    fireEvent.click(screen.getByRole('button', { name: /talk to pointhand/i }));
    const dialog = await screen.findByRole('dialog');
    expect(slot.contains(dialog)).toBe(true);
    expect(dialog.className).not.toContain('absolute');
    slot.remove();
  });

  it('cancel does not start', async () => {
    const start = vi.fn().mockResolvedValue('disclosure');
    const accept = vi.fn();
    render(
      <VoiceButton status={status} state={{ state: 'off' }} start={start} stop={vi.fn()} acceptDisclosure={accept} />,
    );
    fireEvent.click(screen.getByRole('button', { name: /talk to pointhand/i }));
    fireEvent.click(await screen.findByRole('button', { name: /cancel/i }));
    expect(accept).not.toHaveBeenCalled();
    expect(start).toHaveBeenCalledOnce();
  });

  it('stops when on and shows the waveform', () => {
    const stop = vi.fn().mockResolvedValue(undefined);
    render(
      <VoiceButton status={status} state={{ state: 'listening' }} start={vi.fn()} stop={stop} acceptDisclosure={vi.fn()} />,
    );
    expect(screen.getByTestId('voice-waveform')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /stop voice/i }));
    expect(stop).toHaveBeenCalledOnce();
  });

  it('explains a missing key', async () => {
    render(
      <VoiceButton status={status} state={{ state: 'off' }} start={vi.fn().mockResolvedValue('no_key')} stop={vi.fn()} acceptDisclosure={vi.fn()} />,
    );
    fireEvent.click(screen.getByRole('button', { name: /talk to pointhand/i }));
    expect((await screen.findByRole('alert')).textContent).toContain('OpenAI Realtime API key');
  });

  it('says clearly when Ollama is not running (local mode)', () => {
    render(
      <VoiceButton
        status={{ ...status, provider: 'local', provider_name: 'Local (on this PC)', needs_key: false }}
        state={{ state: 'error', code: 'ollama_not_running', message: 'Ollama is not running.' }}
        start={vi.fn()}
        stop={vi.fn()}
        acceptDisclosure={vi.fn()}
      />,
    );
    expect(screen.getByRole('alert').textContent).toMatch(/Ollama is not running\. Start Ollama/);
  });

  it('points to the model downloads when local models are missing', async () => {
    const start = vi.fn().mockResolvedValue('models_missing');
    render(<VoiceButton status={status} state={{ state: 'off' }} start={start} stop={vi.fn()} acceptDisclosure={vi.fn()} />);
    fireEvent.click(screen.getByRole('button', { name: /talk to pointhand/i }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/Download the local voice models/);
  });

  it('shows an untranslated error message as it came', () => {
    render(
      <VoiceButton status={status} state={{ state: 'error', message: 'Voice stopped working.' }} start={vi.fn()} stop={vi.fn()} acceptDisclosure={vi.fn()} />,
    );
    expect(screen.getByRole('alert').textContent).toBe('Voice stopped working.');
  });

  it('offers dictation when off and shows it while dictating', async () => {
    const dictate = vi.fn().mockResolvedValue('started');
    const { rerender } = render(
      <VoiceButton status={status} state={{ state: 'off' }} start={vi.fn()} stop={vi.fn()} acceptDisclosure={vi.fn()} dictate={dictate} />,
    );
    fireEvent.click(screen.getByRole('button', { name: /dictate/i }));
    await waitFor(() => expect(dictate).toHaveBeenCalledOnce());
    const stop = vi.fn().mockResolvedValue(undefined);
    rerender(
      <VoiceButton
        status={status}
        state={{ state: 'listening' }}
        start={vi.fn()}
        stop={stop}
        acceptDisclosure={vi.fn()}
        dictate={dictate}
        mode="dictation"
        dictationNotice="dictation_refused"
      />,
    );
    expect(screen.getByText('Dictating')).toBeTruthy();
    expect(screen.queryByRole('button', { name: /dictate:/i })).toBeNull();
    expect(screen.getByRole('alert').textContent).toContain('password');
    fireEvent.click(screen.getByRole('button', { name: /stop dictation/i }));
    expect(stop).toHaveBeenCalledOnce();
  });

  it('dictation without the Whisper model points to the download', async () => {
    render(
      <VoiceButton
        status={status}
        state={{ state: 'off' }}
        start={vi.fn()}
        stop={vi.fn()}
        acceptDisclosure={vi.fn()}
        dictate={vi.fn().mockResolvedValue('models_missing')}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: /dictate/i }));
    expect((await screen.findByRole('alert')).textContent).toContain('Settings');
  });

  it('explains the monthly cap, at start and when a session is ended by it', async () => {
    const start = vi.fn().mockResolvedValue('usage_cap');
    const { unmount } = render(
      <VoiceButton status={status} state={{ state: 'off' }} start={start} stop={vi.fn()} acceptDisclosure={vi.fn()} />,
    );
    fireEvent.click(screen.getByRole('button', { name: /talk to pointhand/i }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/monthly voice cap/);
    unmount();
    render(
      <VoiceButton
        status={status}
        state={{ state: 'error', code: 'usage_cap', message: 'The monthly voice cap is reached.' }}
        start={vi.fn()}
        stop={vi.fn()}
        acceptDisclosure={vi.fn()}
      />,
    );
    expect(screen.getByRole('alert').textContent).toMatch(/Settings → Sound → Voice → Usage/);
  });
});
