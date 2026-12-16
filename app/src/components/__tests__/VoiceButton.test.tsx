// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { VoiceButton } from '../VoiceButton';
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
});
