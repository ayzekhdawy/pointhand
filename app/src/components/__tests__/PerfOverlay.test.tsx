// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { act, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PerfOverlay, summarizeFrames } from '../PerfOverlay';

afterEach(() => vi.restoreAllMocks());

describe('summarizeFrames', () => {
  it('reports fps and the slowest frame', () => {
    expect(summarizeFrames([])).toEqual({ fps: 0, worstMs: 0 });
    expect(summarizeFrames([5, 5])).toEqual({ fps: 0, worstMs: 0 });
    expect(summarizeFrames([0, 16, 32, 80])).toEqual({ fps: 38, worstMs: 48 });
  });
});

describe('PerfOverlay', () => {
  it('updates from animation frames and stops on unmount', () => {
    const queue: FrameRequestCallback[] = [];
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((cb) => {
      queue.push(cb);
      return queue.length;
    });
    const cancel = vi
      .spyOn(window, 'cancelAnimationFrame')
      .mockImplementation(() => {});
    const { unmount } = render(<PerfOverlay />);
    const step = (t: number) => act(() => queue.shift()!(t));
    step(0);
    step(300);
    expect(screen.getByRole('status').textContent).toContain('worst 300 ms');
    expect(screen.getByText(/worst/).className).toContain('danger');
    step(316);
    step(600);
    expect(screen.getByRole('status').textContent).toMatch(/fps/);
    for (let t = 616; t <= 900; t += 16) step(t);
    step(1600);
    unmount();
    expect(cancel).toHaveBeenCalled();
  });
});
