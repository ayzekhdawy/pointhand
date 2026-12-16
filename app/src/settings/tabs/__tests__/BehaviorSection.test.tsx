// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { BehaviorSection, MAX_INSTRUCTIONS } from '../BehaviorSection';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';
import type { RawAppConfig } from '../../types';

function config(agent: Partial<RawAppConfig['agent']> = {}): RawAppConfig {
  return { agent: { provider: 'openai', model: 'm', base_url: '', ...agent } } as unknown as RawAppConfig;
}

describe('BehaviorSection', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (cmd: string, args?: { section?: string; key?: string; value?: unknown }) => {
      if (cmd === 'set_config_field') return config({ [args?.key as string]: args?.value } as Partial<RawAppConfig['agent']>);
      if (cmd === 'preview_system_prompts') return { worker: 'Worker prompt\nAlways answer in Turkish.', voice: 'Voice prompt' };
      return undefined;
    });
  });

  it('defaults to balanced and fast when the file has no values', () => {
    render(<BehaviorSection config={config()} resyncToken={0} onSaved={() => {}} />);
    expect((screen.getByRole('radio', { name: 'Balanced' }) as HTMLInputElement).checked).toBe(true);
    const mouse = screen.getByRole('radiogroup', { name: 'Mouse speed' });
    expect((mouse.querySelector('input[value="fast"]') as HTMLInputElement).checked).toBe(true);
  });

  it('saves model and mouse speed to [agent]', async () => {
    render(<BehaviorSection config={config()} resyncToken={0} onSaved={() => {}} />);
    fireEvent.click(screen.getByRole('radio', { name: 'Economy' }));
    fireEvent.click(screen.getByRole('radio', { name: 'Followable' }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_config_field', { section: 'agent', key: 'speed', value: 'economy' }),
    );
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_config_field', {
        section: 'agent',
        key: 'mouse_speed',
        value: 'followable',
      }),
    );
  });

  it('caps instructions, counts characters and previews the final prompt', async () => {
    render(<BehaviorSection config={config()} resyncToken={0} onSaved={() => {}} />);
    const box = screen.getByRole('textbox') as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: 'z'.repeat(MAX_INSTRUCTIONS + 50) } });
    expect(box.value.length).toBe(MAX_INSTRUCTIONS);
    expect(screen.getByText(MAX_INSTRUCTIONS + ' / ' + MAX_INSTRUCTIONS)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /preview the final prompt/i }));
    const preview = await screen.findByLabelText('Prompt preview');
    expect(preview.textContent).toContain('Always answer in Turkish.');
    expect(preview.textContent).toContain('Voice prompt');
  });

  it('keep focus is a switch', async () => {
    render(<BehaviorSection config={config()} resyncToken={0} onSaved={() => {}} />);
    fireEvent.click(screen.getByRole('switch', { name: 'Keep focus in PointHand' }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_config_field', { section: 'agent', key: 'keep_focus', value: true }),
    );
  });
});
