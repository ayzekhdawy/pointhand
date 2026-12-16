// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import React from 'react';
import { MinibarView } from '../MinibarView';

// Mock framer-motion
vi.mock('framer-motion', () => ({
  motion: {
    div: ({ children, ...props }: React.HTMLAttributes<HTMLDivElement> & { initial?: unknown; animate?: unknown; exit?: unknown; transition?: unknown }) =>
      React.createElement('div', props, children),
  },
  AnimatePresence: ({ children }: { children: React.ReactNode }) =>
    React.createElement(React.Fragment, null, children),
}));

describe('MinibarView', () => {
  it('should render the logo icon', () => {
    render(<MinibarView status={null} lastMessage={null} onClick={() => {}} />);
    const img = screen.getByAltText('PointHand');
    expect(img).toBeDefined();
  });

  it('should call onClick on pointer down + up without movement', () => {
    const onClick = vi.fn();
    const { container } = render(<MinibarView status={null} lastMessage={null} onClick={onClick} />);
    const el = container.firstChild as HTMLElement;
    fireEvent.pointerDown(el, { clientX: 10, clientY: 10 });
    fireEvent.pointerUp(el, { clientX: 10, clientY: 10 });
    expect(onClick).toHaveBeenCalledOnce();
  });

  it('should NOT call onClick when pointer moves beyond threshold', () => {
    const onClick = vi.fn();
    const { container } = render(<MinibarView status={null} lastMessage={null} onClick={onClick} />);
    const el = container.firstChild as HTMLElement;
    fireEvent.pointerDown(el, { clientX: 10, clientY: 10 });
    // Simulate a move beyond the 3px threshold
    fireEvent.pointerMove(el, { clientX: 20, clientY: 10 });
    fireEvent.pointerUp(el, { clientX: 20, clientY: 10 });
    expect(onClick).not.toHaveBeenCalled();
  });

  it('should render with idle status dot', () => {
    render(<MinibarView status="idle" lastMessage={null} onClick={() => {}} />);
    const dot = document.querySelector('[class~="bg-[var(--ph-color-success)]"]');
    expect(dot).not.toBeNull();
  });

  it('should render with executing status dot', () => {
    render(<MinibarView status="executing" lastMessage={null} onClick={() => {}} />);
    const dot = document.querySelector('[class~="bg-[var(--ph-color-warning)]"]');
    expect(dot).not.toBeNull();
  });

  it('should render with error status dot', () => {
    render(<MinibarView status="error" lastMessage={null} onClick={() => {}} />);
    const dot = document.querySelector('[class~="bg-[var(--ph-color-danger)]"]');
    expect(dot).not.toBeNull();
  });

  it('should pulse during active agent status', () => {
    render(<MinibarView status="analyzing" lastMessage={null} onClick={() => {}} />);
    const dot = document.querySelector('.animate-pulse');
    expect(dot).not.toBeNull();
  });

  it('hides Stop and Pause when no task runs', () => {
    render(<MinibarView status={null} lastMessage={null} onClick={() => {}} onStop={() => {}} onPauseToggle={() => {}} />);
    expect(screen.queryByRole('button', { name: 'Stop all' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Pause all' })).toBeNull();
  });

  it('Stop and Pause work without restoring the window', () => {
    const onClick = vi.fn();
    const onStop = vi.fn();
    const onPauseToggle = vi.fn();
    const { rerender } = render(
      <MinibarView status="executing" lastMessage={null} onClick={onClick} running onStop={onStop} onPauseToggle={onPauseToggle} />,
    );
    const stop = screen.getByRole('button', { name: 'Stop all' });
    fireEvent.pointerDown(stop);
    fireEvent.pointerUp(stop);
    fireEvent.click(stop);
    expect(onStop).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: 'Pause all' }));
    expect(onPauseToggle).toHaveBeenCalledOnce();
    expect(onClick).not.toHaveBeenCalled();
    rerender(
      <MinibarView status="executing" lastMessage={null} onClick={onClick} running paused onStop={onStop} onPauseToggle={onPauseToggle} />,
    );
    expect(screen.getByRole('button', { name: 'Resume all' }).getAttribute('aria-pressed')).toBe('true');
  });

  it('shows a red dot only while debug recording saves frames', () => {
    const { rerender } = render(<MinibarView status="executing" lastMessage={null} onClick={vi.fn()} running />);
    expect(screen.queryByRole('img', { name: 'Saving screen frames for debugging' })).toBeNull();
    rerender(<MinibarView status="executing" lastMessage={null} onClick={vi.fn()} running recording />);
    expect(screen.getByRole('img', { name: 'Saving screen frames for debugging' })).toBeTruthy();
  });
  it('shows how many shell commands are running', () => {
    render(<MinibarView status={null} lastMessage={null} onClick={() => {}} commands={2} />);
    expect(screen.getByRole('status').textContent).toBe('2');
    expect(screen.getByLabelText('2 command(s) running')).toBeTruthy();
  });

  it('hides the commands chip when none run', () => {
    render(<MinibarView status={null} lastMessage={null} onClick={() => {}} />);
    expect(screen.queryByLabelText(/command\(s\) running/)).toBeNull();
  });
  it('shows the Developer mode badge only while a relaxation is on', () => {
    const { rerender } = render(<MinibarView status={null} lastMessage={null} onClick={() => {}} />);
    expect(screen.queryByRole('img', { name: /Developer mode/ })).toBeNull();
    rerender(<MinibarView status={null} lastMessage={null} onClick={() => {}} devMode />);
    expect(screen.getByRole('img', { name: /Developer mode/ }).textContent).toBe('DEV');
  });
  it('shows the live caption while the agent acts', () => {
    const { rerender } = render(<MinibarView status={null} lastMessage={null} onClick={() => {}} />);
    expect(screen.queryByText('Clicking "Send"')).toBeNull();
    rerender(<MinibarView status={null} lastMessage={null} onClick={() => {}} caption={'Clicking "Send"'} />);
    expect(screen.getByText('Clicking "Send"').getAttribute('aria-live')).toBe('polite');
  });
  it('shows the voice state while voice is on', () => {
    const { rerender } = render(<MinibarView status={null} lastMessage={null} onClick={() => {}} />);
    expect(screen.queryByTestId('minibar-voice')).toBeNull();
    rerender(<MinibarView status={null} lastMessage={null} onClick={() => {}} voiceState="listening" />);
    expect(screen.getByTestId('minibar-voice').textContent).toBe('Listening');
    expect(screen.getByTestId('minibar-mic-dot')).toBeTruthy();
    rerender(<MinibarView status={null} lastMessage={null} onClick={() => {}} voiceState="paused" />);
    expect(screen.queryByTestId('minibar-mic-dot')).toBeNull();
  });
});

