// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { IntegrationsList, methodText, type IntegrationStatus } from '../IntegrationsList';
import { invoke as mockInvoke } from '../../../testUtils/mocks/tauri';

const row = (over: Partial<IntegrationStatus>): IntegrationStatus => ({
  id: 'cursor',
  name: 'Cursor',
  installed: true,
  connected: false,
  method: 'file',
  path: 'C:/Users/me/.cursor/mcp.json',
  docs: 'https://cursor.com/docs/context/mcp',
  skill: false,
  ...over,
});

let status: IntegrationStatus[] = [];

describe('IntegrationsList', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    status = [
      row({}),
      row({ id: 'claude_code', name: 'Claude Code', method: 'cli', path: null, skill: true }),
      row({ id: 'windsurf', name: 'Windsurf', installed: false }),
    ];
    mockInvoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'integrations_status') return status;
      if (cmd === 'integration_connect') {
        status = status.map((s) => (s.id === (args as { id: string }).id ? { ...s, connected: true } : s));
        return { tools: 39, backup: 'C:/Users/me/.cursor/mcp.json.pointhand-backup-1', restart_hint: 'Reload the window.' };
      }
      if (cmd === 'integration_snippet') return '{"mcpServers":{}}';
      return undefined;
    });
  });

  it('describes how each client is connected', () => {
    expect(methodText(row({}))).toMatch(/backup is kept/);
    expect(methodText(row({ method: 'cli' }))).toMatch(/command line/);
    expect(methodText(row({ method: 'copy' }))).toMatch(/Copy the config/);
  });

  it('connects, reports the tool count and backup, then offers Disconnect', async () => {
    render(<IntegrationsList />);
    fireEvent.click(await screen.findByRole('button', { name: 'Connect Cursor' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('integration_connect', { id: 'cursor', skill: false }));
    expect((await screen.findByRole('status')).textContent).toMatch(/39 tools.*Reload the window.*Backup/);
    expect(await screen.findByRole('button', { name: 'Disconnect Cursor' })).toBeTruthy();
  });

  it('installs the skill only with consent', async () => {
    render(<IntegrationsList />);
    fireEvent.click(await screen.findByRole('checkbox', { name: /skill for claude code/i }));
    fireEvent.click(screen.getByRole('button', { name: 'Connect Claude Code' }));
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('integration_connect', { id: 'claude_code', skill: true }));
  });

  it('copies a config for other clients', async () => {
    if (!navigator.clipboard) {
      Object.defineProperty(navigator, 'clipboard', { value: { writeText: async () => undefined }, configurable: true });
    }
    const writeText = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue(undefined);
    render(<IntegrationsList />);
    fireEvent.click(await screen.findByRole('button', { name: 'Copy config for other clients' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('{"mcpServers":{}}'));
  });

  it('compact mode shows only tools found on this PC', async () => {
    render(<IntegrationsList compact />);
    await screen.findByText('Cursor');
    expect(screen.queryByText('Windsurf')).toBeNull();
    expect(screen.queryByRole('button', { name: /help for/i })).toBeNull();
  });
});
