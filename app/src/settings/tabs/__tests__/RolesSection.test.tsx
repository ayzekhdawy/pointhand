// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { RolesSection, toRoles } from '../RolesSection';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';

describe('RolesSection', () => {
  let stored: unknown;
  beforeEach(() => {
    stored = { background: { provider: '', model: '', base_url: '' } };
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { settings?: unknown }) => {
      if (cmd === 'get_role_providers') return stored;
      if (cmd === 'set_role_providers') {
        stored = args!.settings;
        return stored;
      }
      return undefined;
    });
  });

  it('background tasks follow the Agent provider until set', async () => {
    render(<RolesSection />);
    const select = (await screen.findByLabelText('Background task provider')) as HTMLSelectElement;
    expect(select.value).toBe('');
    expect(screen.queryByLabelText('Background task model')).toBeNull();
    expect(screen.queryByPlaceholderText(/key/i)).toBeNull();
  });

  it('can send background tasks to Ollama with a model', async () => {
    render(<RolesSection />);
    fireEvent.change(await screen.findByLabelText('Background task provider'), { target: { value: 'ollama' } });
    await waitFor(() => expect(stored).toEqual({ background: { provider: 'ollama', model: 'qwen2.5:3b', base_url: '' } }));
    const model = await screen.findByLabelText('Background task model');
    fireEvent.change(model, { target: { value: 'llama3.2:3b' } });
    fireEvent.blur(model);
    await waitFor(() => expect(stored).toEqual({ background: { provider: 'ollama', model: 'llama3.2:3b', base_url: '' } }));
    expect(screen.getByText(/Ollama must be running/)).toBeTruthy();
  });

  it('reads only well-formed values', () => {
    expect(toRoles(null)).toEqual({ background: { provider: '', model: '', base_url: '' } });
    expect(toRoles({ background: { provider: 'openai', model: 3 } })).toEqual({
      background: { provider: 'openai', model: '', base_url: '' },
    });
  });
});
