// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { __mockWindow } from '../../testUtils/mocks/tauri-window';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppearanceSetting } from '../../settings/components/AppearanceSetting';
import {
  applyWindowMaterial,
  MATERIALS_KEY,
  PointHandThemeProvider,
  readMaterialsEnabled,
  usePointHandTheme,
  writeMaterialsEnabled,
} from '..';

const invokeMock = vi.mocked(invoke);
const root = document.documentElement;

beforeEach(() => {
  localStorage.clear();
  invokeMock.mockReset();
  __mockWindow.setTheme.mockClear();
});
afterEach(() => {
  delete root.dataset.material;
  delete root.dataset.theme;
});

describe('materials preference', () => {
  it('defaults to on and round-trips', () => {
    expect(readMaterialsEnabled()).toBe(true);
    writeMaterialsEnabled(false);
    expect(localStorage.getItem(MATERIALS_KEY)).toBe('off');
    expect(readMaterialsEnabled()).toBe(false);
    writeMaterialsEnabled(true);
    expect(localStorage.getItem(MATERIALS_KEY)).toBeNull();
  });
  it('survives unavailable storage', () => {
    const get = vi
      .spyOn(Storage.prototype, 'getItem')
      .mockImplementation(() => {
        throw new Error('denied');
      });
    const rm = vi
      .spyOn(Storage.prototype, 'removeItem')
      .mockImplementation(() => {
        throw new Error('denied');
      });
    expect(readMaterialsEnabled()).toBe(true);
    expect(() => writeMaterialsEnabled(true)).not.toThrow();
    get.mockRestore();
    rm.mockRestore();
  });
});

describe('applyWindowMaterial', () => {
  it('returns what the window draws, and none on anything unexpected', async () => {
    invokeMock.mockResolvedValueOnce('acrylic');
    expect(await applyWindowMaterial('acrylic', true)).toBe('acrylic');
    expect(invokeMock).toHaveBeenCalledWith('apply_window_material', {
      material: 'acrylic',
      enabled: true,
    });
    invokeMock.mockResolvedValueOnce(undefined);
    expect(await applyWindowMaterial('mica', true)).toBe('none');
    invokeMock.mockRejectedValueOnce(new Error('no window'));
    expect(await applyWindowMaterial('mica', true)).toBe('none');
  });
});

describe('provider with a material', () => {
  it('marks <html> when the backdrop is drawn and clears it when switched off', async () => {
    invokeMock.mockImplementation(async (_cmd, args) =>
      (args as { enabled?: boolean } | undefined)?.enabled ? 'mica' : 'none',
    );
    render(
      <PointHandThemeProvider material="mica">
        <AppearanceSetting />
      </PointHandThemeProvider>,
    );
    await waitFor(() => expect(root.dataset.material).toBe('mica'));
    fireEvent.click(
      screen.getByRole('switch', { name: 'Transparency effects' }),
    );
    await waitFor(() => expect(root.dataset.material).toBeUndefined());
    expect(localStorage.getItem(MATERIALS_KEY)).toBe('off');

    // Another window turns it back on.
    localStorage.removeItem(MATERIALS_KEY);
    act(() => {
      window.dispatchEvent(new StorageEvent('storage', { key: MATERIALS_KEY }));
    });
    await waitFor(() => expect(root.dataset.material).toBe('mica'));
  });

  it('syncs the native title bar theme with the choice', async () => {
    invokeMock.mockResolvedValue('none');
    render(
      <PointHandThemeProvider material="acrylic">
        <AppearanceSetting />
      </PointHandThemeProvider>,
    );
    await waitFor(() =>
      expect(__mockWindow.setTheme).toHaveBeenCalledWith(null),
    );
    fireEvent.click(screen.getByLabelText('Light'));
    await waitFor(() =>
      expect(__mockWindow.setTheme).toHaveBeenCalledWith('light'),
    );
  });

  it('ignores a late answer after unmount and survives a window without setTheme', async () => {
    let resolve: (v: string) => void = () => {};
    invokeMock.mockImplementation(() => new Promise((r) => (resolve = r)));
    __mockWindow.setTheme.mockRejectedValueOnce(new Error('not in a window'));
    const { unmount } = render(
      <PointHandThemeProvider material="acrylic">
        <span />
      </PointHandThemeProvider>,
    );
    unmount();
    await act(async () => resolve('acrylic'));
    expect(root.dataset.material).toBeUndefined();
  });

  it('does nothing for a pinned catalogue column', () => {
    render(
      <PointHandThemeProvider forceMode="dark" material="mica">
        <span />
      </PointHandThemeProvider>,
    );
    expect(invokeMock).not.toHaveBeenCalled();
    expect(__mockWindow.setTheme).not.toHaveBeenCalled();
  });
});

describe('usePointHandTheme outside a provider (materials)', () => {
  it('reports no backdrop and writes the switch through', () => {
    const { result } = renderHook(() => usePointHandTheme());
    expect(result.current.material).toBe('none');
    expect(result.current.materialsEnabled).toBe(true);
    result.current.setMaterialsEnabled(false);
    expect(readMaterialsEnabled()).toBe(false);
  });
});
