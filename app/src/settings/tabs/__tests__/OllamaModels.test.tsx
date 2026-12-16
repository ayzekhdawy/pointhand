// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import { OllamaModels, OLLAMA_EVENT, tooBig, type OllamaModelInfo } from '../OllamaModels';
import { invoke as mockInvoke, emitTauriEvent } from '../../../testUtils/mocks/tauri';

const GB = 1e9;

describe('OllamaModels', () => {
  let infos: Record<string, OllamaModelInfo>;
  beforeEach(() => {
    infos = {
      'qwen2.5:3b': { name: 'qwen2.5:3b', installed: false, size: 1.9 * GB, free: 50 * GB, needs: 2.2 * GB },
      'llava:7b': { name: 'llava:7b', installed: true, size: 4.7 * GB, free: 50 * GB, needs: 5 * GB },
    };
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { name?: string }) => {
      if (cmd === 'ollama_model_info') return infos[args?.name as string];
      if (cmd === 'ollama_pull') return undefined;
      return undefined;
    });
  });

  it('shows size and free space before downloading, and skips empty names', async () => {
    render(<OllamaModels names={['qwen2.5:3b', '', 'llava:7b']} />);
    const btn = await screen.findByRole('button', { name: 'Download qwen2.5:3b (1.9 GB)' });
    expect(screen.getAllByText(/50\.0 GB free/).length).toBe(2);
    expect(await screen.findByText('Installed')).toBeTruthy();
    expect(mockInvoke).not.toHaveBeenCalledWith('ollama_pull', expect.anything());
    fireEvent.click(btn);
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('ollama_pull', { name: 'qwen2.5:3b' }));
  });

  it('shows progress, then installed after done', async () => {
    render(<OllamaModels names={['qwen2.5:3b']} />);
    fireEvent.click(await screen.findByRole('button', { name: /Download qwen2.5:3b/ }));
    await act(async () => {
      emitTauriEvent(OLLAMA_EVENT, { event: 'progress', name: 'qwen2.5:3b', done: 50, total: 200 });
    });
    expect(await screen.findByText('25%')).toBeTruthy();
    infos['qwen2.5:3b'] = { ...infos['qwen2.5:3b'], installed: true };
    await act(async () => {
      emitTauriEvent(OLLAMA_EVENT, { event: 'done', name: 'qwen2.5:3b' });
    });
    expect(await screen.findByText('Installed')).toBeTruthy();
  });

  it('refuses to start when the disk is too full and explains a stopped Ollama', async () => {
    infos['qwen2.5:3b'] = { ...infos['qwen2.5:3b'], free: 1 * GB };
    infos['llava:7b'] = { name: 'llava:7b', installed: null, size: null, free: null, needs: null };
    render(<OllamaModels names={['qwen2.5:3b', 'llava:7b']} />);
    expect(await screen.findByText('Not enough disk space')).toBeTruthy();
    expect(await screen.findByText('Ollama is not running')).toBeTruthy();
    expect(screen.getByText(/Install Ollama from ollama.com/)).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('tooBig needs both numbers', () => {
    const base: OllamaModelInfo = { name: 'x', installed: false, size: 10, free: null, needs: 20 };
    expect(tooBig(base)).toBe(false);
    expect(tooBig({ ...base, free: 19 })).toBe(true);
    expect(tooBig({ ...base, free: 20 })).toBe(false);
  });
});
