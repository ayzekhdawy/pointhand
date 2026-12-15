// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Wraps a window's React tree: picks the theme from the user's choice and
 * Windows settings, provides it to Fluent controls and sets `data-theme`
 * (which selects the `--ph-*` variables in `theme.css`) and
 * `data-reduced-motion` on <html> for CSS and Tailwind.
 */

import { FluentProvider } from '@fluentui/react-components';
import {
  createContext,
  type ReactNode,
  use,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
} from 'react';
import type { ThemeMode } from './cssVariables';
import {
  readThemePreference,
  THEME_PREFERENCE_KEY,
  type ThemePreference,
  writeThemePreference,
} from './preference';
import { pointhandThemes } from './themes';
import './theme.css';
import { useSystemAppearance } from './useSystemTheme';

export interface ThemeState {
  /** What the user picked in Settings. */
  preference: ThemePreference;
  /** What is shown now. A Windows contrast theme always wins. */
  mode: ThemeMode;
  reducedMotion: boolean;
  setPreference: (pref: ThemePreference) => void;
}

const ThemeContext = createContext<ThemeState | null>(null);

export function resolveThemeMode(
  preference: ThemePreference,
  system: { dark: boolean; highContrast: boolean },
): ThemeMode {
  if (system.highContrast) return 'highContrast';
  if (preference === 'system') return system.dark ? 'dark' : 'light';
  return preference;
}

export function PointHandThemeProvider({
  children,
  forceMode,
}: {
  children: ReactNode;
  /** Pins a mode (component catalogue and tests). */
  forceMode?: ThemeMode;
}) {
  const system = useSystemAppearance();
  const [preference, setPreference] =
    useState<ThemePreference>(readThemePreference);
  const mode = forceMode ?? resolveThemeMode(preference, system);

  const choosePreference = useCallback((pref: ThemePreference) => {
    writeThemePreference(pref);
    setPreference(pref);
  }, []);

  // Another PointHand window changed the choice.
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === null || e.key === THEME_PREFERENCE_KEY)
        setPreference(readThemePreference());
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);

  useLayoutEffect(() => {
    if (forceMode) return;
    const root = document.documentElement;
    root.dataset.theme = mode;
    root.dataset.reducedMotion = String(system.reducedMotion);
    root.style.colorScheme = mode === 'light' ? 'light' : 'dark';
  }, [mode, system.reducedMotion, forceMode]);

  const value = useMemo<ThemeState>(
    () => ({
      preference,
      mode,
      reducedMotion: system.reducedMotion,
      setPreference: choosePreference,
    }),
    [preference, mode, system.reducedMotion, choosePreference],
  );

  return (
    <ThemeContext value={value}>
      <FluentProvider
        theme={pointhandThemes[mode]}
        // Transparent: window surfaces keep painting their own backgrounds.
        style={
          forceMode
            ? {
                background: 'var(--ph-color-surface-base)',
                color: 'var(--ph-color-text)',
              }
            : { background: 'transparent', display: 'contents' }
        }
        data-theme={mode}
      >
        {children}
      </FluentProvider>
    </ThemeContext>
  );
}

/**
 * Current theme state. Outside a provider (isolated component tests) it
 * reads the stored choice and Windows settings directly.
 */
export function usePointHandTheme(): ThemeState {
  const ctx = use(ThemeContext);
  const system = useSystemAppearance();
  if (ctx) return ctx;
  const preference = readThemePreference();
  return {
    preference,
    mode: resolveThemeMode(preference, system),
    reducedMotion: system.reducedMotion,
    setPreference: writeThemePreference,
  };
}
