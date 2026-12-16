// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, act } from '@testing-library/react';
import React from 'react';
import { AgentIndicator, targetLine } from '../AgentIndicator';
import { emitTauriEvent } from '../../testUtils/mocks/tauri';

// Mock framer-motion
vi.mock('framer-motion', () => ({
  motion: {
    div: ({
      children,
      ...props
    }: React.HTMLAttributes<HTMLDivElement> & {
      initial?: unknown;
      animate?: unknown;
      exit?: unknown;
      transition?: unknown;
    }) => React.createElement('div', props, children),
  },
  AnimatePresence: ({ children }: { children: React.ReactNode }) =>
    React.createElement(React.Fragment, null, children),
}));

const noop = () => {};

describe('AgentIndicator', () => {
  it('should not render when inactive', () => {
    render(
      <AgentIndicator
        isActive={false}
        status="idle"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={null}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />,
    );
    expect(screen.queryByText('Agent')).toBeNull();
  });

  it('should render when active with capturing status', () => {
    render(
      <AgentIndicator
        isActive={true}
        status="capturing"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={null}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />,
    );
    expect(screen.getByText('Capturing screen...')).toBeDefined();
  });

  it('should render when active with analyzing status', () => {
    render(
      <AgentIndicator
        isActive={true}
        status="analyzing"
        lastAction={null}
        reasoning="Looking for the Start button"
        pendingConfirmation={null}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />,
    );
    expect(screen.getByText('Analyzing...')).toBeDefined();
  });

  it('should render last action when provided', () => {
    render(
      <AgentIndicator
        isActive={true}
        status="executing"
        lastAction="Click { x: 100, y: 200 }"
        reasoning={null}
        pendingConfirmation={null}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />,
    );
    expect(screen.getByText('Executing action...')).toBeDefined();
    expect(screen.getByText('Click { x: 100, y: 200 }')).toBeDefined();
  });

  it('should call onStop when stop button is clicked', () => {
    const onStop = vi.fn();
    render(
      <AgentIndicator
        isActive={true}
        status="executing"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={null}
        onStop={onStop}
        onConfirm={noop}
        onReject={noop}
      />,
    );

    fireEvent.click(screen.getByText('Stop'));
    expect(onStop).toHaveBeenCalledOnce();
  });

  it('should render done status correctly', () => {
    render(
      <AgentIndicator
        isActive={true}
        status="done"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={null}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />,
    );
    expect(screen.getByText('Done')).toBeDefined();
  });

  it('should render error status correctly', () => {
    render(
      <AgentIndicator
        isActive={true}
        status="error"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={null}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />,
    );
    expect(screen.getByText('Error')).toBeDefined();
  });

  it('announces status politely and shows the Turkish strings when chosen', () => {
    localStorage.setItem('pointhand.locale', 'tr');
    render(
      <AgentIndicator
        isActive={true}
        status="executing"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={null}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />,
    );
    const status = screen.getByRole('status');
    expect(status.getAttribute('aria-live')).toBe('polite');
    expect(screen.getByRole('button', { name: 'Ajanı durdur' })).toBeTruthy();
    localStorage.clear();
  });

  it('asks for confirmation in an alert dialog with Deny focused', () => {
    const onConfirm = vi.fn();
    const onReject = vi.fn();
    render(
      <AgentIndicator
        isActive={true}
        status="waiting_confirmation"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={{
          action_id: 'a1',
          action: 'type',
          description: 'Send the email',
        }}
        onStop={noop}
        onConfirm={onConfirm}
        onReject={onReject}
      />,
    );
    const dialog = screen.getByRole('alertdialog');
    expect(dialog.getAttribute('aria-labelledby')).toBeTruthy();
    expect(
      document.getElementById(dialog.getAttribute('aria-describedby')!)
        ?.textContent,
    ).toContain('Send the email');
    const deny = screen.getByRole('button', { name: 'Deny' });
    expect(document.activeElement).toBe(deny);
    fireEvent.click(deny);
    expect(onReject).toHaveBeenCalledWith('a1');
  });

  it('arms Allow only after the countdown', () => {
    vi.useFakeTimers();
    try {
      const onConfirm = vi.fn();
      render(
        <AgentIndicator
          isActive
          status="waiting_confirmation"
          lastAction={null}
          reasoning={null}
          pendingConfirmation={{ action_id: 'a2', action: 'click on "Send"', description: 'Sends a message' }}
          onStop={() => {}}
          onConfirm={onConfirm}
          onReject={() => {}}
        />,
      );
      expect(screen.getByText('click on "Send"')).toBeTruthy();
      const allow = screen.getByRole('button', { name: 'Allow' }) as HTMLButtonElement;
      expect(allow.disabled).toBe(true);
      expect(allow.textContent).toContain('(3)');
      fireEvent.click(allow);
      expect(onConfirm).not.toHaveBeenCalled();
      act(() => {
        vi.advanceTimersByTime(2000);
      });
      expect(allow.textContent).toContain('(1)');
      act(() => {
        vi.advanceTimersByTime(1000);
      });
      expect(allow.disabled).toBe(false);
      fireEvent.click(allow);
      expect(onConfirm).toHaveBeenCalledWith('a2');
    } finally {
      vi.useRealTimers();
    }
  });

  it('names the target and points at it on request', () => {
    const onShowTarget = vi.fn();
    render(
      <AgentIndicator
        isActive={true}
        status="waiting_confirmation"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={{
          action_id: '7',
          action: 'click on "Send"',
          description: 'sends a message',
          target: { window_id: 3, element_index: 4, role: 'Button', element: 'Send', app: 'outlook.exe', title: 'Inbox' },
        }}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
        onShowTarget={onShowTarget}
      />,
    );
    expect(screen.getByText('Target: Button "Send" · Inbox')).toBeDefined();
    fireEvent.click(screen.getByText('Show on screen'));
    expect(onShowTarget).toHaveBeenCalledWith('7');
  });

  it('hides Show on screen when the action has no element', () => {
    render(
      <AgentIndicator
        isActive={true}
        status="waiting_confirmation"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={{
          action_id: '8',
          action: 'press Enter',
          description: 'can send',
          target: { window_id: 3, element_index: null, role: null, element: null, app: 'outlook.exe', title: 'Inbox' },
        }}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
        onShowTarget={vi.fn()}
      />,
    );
    expect(screen.getByText('Target: Inbox')).toBeDefined();
    expect(screen.queryByText('Show on screen')).toBeNull();
  });

  it('targetLine handles missing parts', () => {
    expect(targetLine(null)).toBeNull();
    expect(targetLine({ window_id: null, element_index: null, role: null, element: 'OK', app: '', title: '' })).toBe('"OK"');
    expect(targetLine({ window_id: null, element_index: null, role: null, element: null, app: 'notepad.exe', title: '' })).toBe('notepad.exe');
  });
  it('arms Allow at once when Developer mode turns the countdown off, and waits again when off', async () => {
    const props = {
      isActive: true,
      status: 'waiting_confirmation' as const,
      lastAction: null,
      reasoning: null,
      pendingConfirmation: { action_id: 'a3', action: 'click on "Send"', description: 'Sends' },
      onStop: () => {},
      onConfirm: () => {},
      onReject: () => {},
    };
    const { unmount } = render(<AgentIndicator {...props} />);
    const allow = screen.getByRole('button', { name: 'Allow' }) as HTMLButtonElement;
    expect(allow.disabled).toBe(true);
    await act(async () => {});
    act(() => emitTauriEvent('pointhand://devmode', { enabled: true, switches: { no_countdown: true } }));
    expect(allow.disabled).toBe(false);
    unmount();
    // Master off (the app's default): a new card waits again.
    render(<AgentIndicator {...props} pendingConfirmation={{ ...props.pendingConfirmation, action_id: 'a4' }} />);
    expect((screen.getByRole('button', { name: 'Allow' }) as HTMLButtonElement).disabled).toBe(true);
  });
  it('has no countdown in Fluid mode', async () => {
    render(
      <AgentIndicator
        isActive
        status="waiting_confirmation"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={{ action_id: 'f1', action: 'click on "Pay"', description: 'Pays' }}
        onStop={() => {}}
        onConfirm={() => {}}
        onReject={() => {}}
      />,
    );
    const allow = screen.getByRole('button', { name: 'Allow' }) as HTMLButtonElement;
    expect(allow.disabled).toBe(true);
    await act(async () => {});
    act(() => emitTauriEvent('pointhand://autonomy', { mode: 'fluid' }));
    expect(allow.disabled).toBe(false);
    act(() => emitTauriEvent('pointhand://autonomy', { mode: 'careful' }));
    expect(allow.disabled).toBe(true);
  });
});
