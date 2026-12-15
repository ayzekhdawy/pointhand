// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  within,
} from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppearanceSetting } from '../../settings/components/AppearanceSetting';
import {
  PointHandThemeProvider,
  readSystemAppearance,
  readThemePreference,
  resolveThemeMode,
  THEME_PREFERENCE_KEY,
  usePointHandTheme,
  useSystemAppearance,
  writeThemePreference,
} from '..';

type Listener = () => void;
const media: Record<string, { matches: boolean; listeners: Set<Listener> }> =
  {};

function installMatchMedia(state: {
  dark?: boolean;
  hc?: boolean;
  reduced?: boolean;
}) {
  const set = (q: string, v: boolean) => {
    media[q] = media[q] ?? { matches: v, listeners: new Set() };
    media[q].matches = v;
  };
  set('(prefers-color-scheme: dark)', state.dark ?? true);
  set('(forced-colors: active)', state.hc ?? false);
  set('(prefers-reduced-motion: reduce)', state.reduced ?? false);
  window.matchMedia = ((q: string) => ({
    get matches() {
      return media[q]?.matches ?? false;
    },
    media: q,
    addEventListener: (_: string, l: Listener) => media[q]?.listeners.add(l),
    removeEventListener: (_: string, l: Listener) =>
      media[q]?.listeners.delete(l),
  })) as unknown as typeof window.matchMedia;
}

function windowsChanges(q: string, v: boolean) {
  act(() => {
    media[q].matches = v;
    media[q].listeners.forEach((l) => l());
  });
}

const original = window.matchMedia;
beforeEach(() => localStorage.clear());
afterEach(() => {
  window.matchMedia = original;
  for (const k of Object.keys(media)) delete media[k];
  delete document.documentElement.dataset.theme;
});

describe('resolveThemeMode', () => {
  it('follows Windows by default, honours a manual choice, and contrast themes win', () => {
    expect(
      resolveThemeMode('system', { dark: true, highContrast: false }),
    ).toBe('dark');
    expect(
      resolveThemeMode('system', { dark: false, highContrast: false }),
    ).toBe('light');
    expect(resolveThemeMode('light', { dark: true, highContrast: false })).toBe(
      'light',
    );
    expect(resolveThemeMode('dark', { dark: false, highContrast: false })).toBe(
      'dark',
    );
    expect(resolveThemeMode('light', { dark: false, highContrast: true })).toBe(
      'highContrast',
    );
  });
});

describe('theme preference storage', () => {
  it('round-trips and ignores junk', () => {
    expect(readThemePreference()).toBe('system');
    writeThemePreference('light');
    expect(localStorage.getItem(THEME_PREFERENCE_KEY)).toBe('light');
    expect(readThemePreference()).toBe('light');
    writeThemePreference('system');
    expect(localStorage.getItem(THEME_PREFERENCE_KEY)).toBeNull();
    localStorage.setItem(THEME_PREFERENCE_KEY, 'purple');
    expect(readThemePreference()).toBe('system');
  });
  it('survives unavailable storage', () => {
    const get = vi
      .spyOn(Storage.prototype, 'getItem')
      .mockImplementation(() => {
        throw new Error('denied');
      });
    const setItem = vi
      .spyOn(Storage.prototype, 'setItem')
      .mockImplementation(() => {
        throw new Error('denied');
      });
    expect(readThemePreference()).toBe('system');
    expect(() => writeThemePreference('dark')).not.toThrow();
    get.mockRestore();
    setItem.mockRestore();
  });
});

describe('useSystemAppearance', () => {
  it('defaults to dark without matchMedia', () => {
    // jsdom has no matchMedia.
    (window as { matchMedia?: unknown }).matchMedia = undefined;
    expect(readSystemAppearance()).toEqual({
      dark: true,
      highContrast: false,
      reducedMotion: false,
    });
    const { result } = renderHook(() => useSystemAppearance());
    expect(result.current.dark).toBe(true);
  });
  it('live-updates when Windows settings change and keeps a stable snapshot', () => {
    installMatchMedia({ dark: false });
    const { result, unmount } = renderHook(() => useSystemAppearance());
    expect(result.current).toEqual({
      dark: false,
      highContrast: false,
      reducedMotion: false,
    });
    expect(readSystemAppearance()).toBe(readSystemAppearance());
    windowsChanges('(prefers-color-scheme: dark)', true);
    expect(result.current.dark).toBe(true);
    windowsChanges('(prefers-reduced-motion: reduce)', true);
    expect(result.current.reducedMotion).toBe(true);
    unmount();
    expect(media['(prefers-color-scheme: dark)'].listeners.size).toBe(0);
  });
});

describe('PointHandThemeProvider', () => {
  it('sets data-theme on <html> and switches with Windows', () => {
    installMatchMedia({ dark: false });
    render(
      <PointHandThemeProvider>
        <span>hi</span>
      </PointHandThemeProvider>,
    );
    const root = document.documentElement;
    expect(root.dataset.theme).toBe('light');
    expect(root.style.colorScheme).toBe('light');
    windowsChanges('(prefers-color-scheme: dark)', true);
    expect(root.dataset.theme).toBe('dark');
    windowsChanges('(forced-colors: active)', true);
    expect(root.dataset.theme).toBe('highContrast');
    expect(root.style.colorScheme).toBe('dark');
    windowsChanges('(prefers-reduced-motion: reduce)', true);
    expect(root.dataset.reducedMotion).toBe('true');
  });

  it('applies a choice made in Settings and syncs choices from other windows', () => {
    installMatchMedia({ dark: true });
    render(
      <PointHandThemeProvider>
        <AppearanceSetting />
      </PointHandThemeProvider>,
    );
    const root = document.documentElement;
    expect(root.dataset.theme).toBe('dark');
    fireEvent.click(screen.getByLabelText('Light'));
    expect(root.dataset.theme).toBe('light');
    expect(localStorage.getItem(THEME_PREFERENCE_KEY)).toBe('light');

    localStorage.setItem(THEME_PREFERENCE_KEY, 'dark');
    act(() => {
      window.dispatchEvent(
        new StorageEvent('storage', { key: THEME_PREFERENCE_KEY }),
      );
    });
    expect(root.dataset.theme).toBe('dark');
    act(() => {
      window.dispatchEvent(new StorageEvent('storage', { key: 'unrelated' }));
    });
    expect(root.dataset.theme).toBe('dark');
    localStorage.clear();
    act(() => {
      window.dispatchEvent(new StorageEvent('storage', { key: null }));
    });
    expect(
      (
        within(
          screen.getByRole('radiogroup', { name: 'Theme' }),
        ).getByLabelText('Same as Windows') as HTMLInputElement
      ).checked,
    ).toBe(true);
  });

  it('explains when a Windows contrast theme overrides the choice', () => {
    installMatchMedia({ hc: true });
    render(
      <PointHandThemeProvider>
        <AppearanceSetting />
      </PointHandThemeProvider>,
    );
    fireEvent.focus(screen.getByRole('button', { name: 'About Theme' }));
    expect(
      screen
        .getAllByRole('tooltip')
        .some((el) => el.textContent?.includes('contrast theme')),
    ).toBe(true);
  });

  it('pins a mode for the component catalogue without touching <html>', () => {
    const { container } = render(
      <PointHandThemeProvider forceMode="light">
        <span>pinned</span>
      </PointHandThemeProvider>,
    );
    expect(container.querySelector('[data-theme="light"]')).not.toBeNull();
    expect(document.documentElement.dataset.theme).toBeUndefined();
  });
});

describe('usePointHandTheme outside a provider', () => {
  it('reads the stored choice and writes through', () => {
    installMatchMedia({ dark: true });
    localStorage.setItem(THEME_PREFERENCE_KEY, 'light');
    const { result } = renderHook(() => usePointHandTheme());
    expect(result.current.mode).toBe('light');
    result.current.setPreference('dark');
    expect(readThemePreference()).toBe('dark');
  });
});
