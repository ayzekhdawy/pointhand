// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import React from 'react';
import { AgentIndicator } from '../AgentIndicator';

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
    fireEvent.click(screen.getByRole('button', { name: 'Allow' }));
    expect(onConfirm).toHaveBeenCalledWith('a1');
  });
});
