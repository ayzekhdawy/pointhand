// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Wraps a window's React tree: picks the theme from the user's choice and
 * Windows settings, provides it to Fluent controls and sets `data-theme`
 * (which selects the `--ph-*` variables in `theme.css`) and
 * `data-reduced-motion` on <html> for CSS and Tailwind. With a `material`
 * it also asks the window for Mica/Acrylic and sets `data-material`.
 */

import { FluentProvider } from '@fluentui/react-components';
import { getCurrentWindow } from '@tauri-apps/api/window';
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
  applyWindowMaterial,
  MATERIALS_KEY,
  readMaterialsEnabled,
  type WindowMaterial,
  writeMaterialsEnabled,
} from './materials';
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
  /** Whether Mica/Acrylic are allowed (Settings). */
  materialsEnabled: boolean;
  setMaterialsEnabled: (enabled: boolean) => void;
  /** What this window draws now. */
  material: WindowMaterial;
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
  material: requestedMaterial,
}: {
  children: ReactNode;
  /** Pins a mode (component catalogue and tests). */
  forceMode?: ThemeMode;
  /** Backdrop this window wants when Windows and the user allow it. */
  material?: Exclude<WindowMaterial, 'none'>;
}) {
  const system = useSystemAppearance();
  const [preference, setPreference] =
    useState<ThemePreference>(readThemePreference);
  const mode = forceMode ?? resolveThemeMode(preference, system);
  const [materialsEnabled, setMaterialsEnabledState] =
    useState<boolean>(readMaterialsEnabled);
  const [material, setMaterial] = useState<WindowMaterial>('none');

  const choosePreference = useCallback((pref: ThemePreference) => {
    writeThemePreference(pref);
    setPreference(pref);
  }, []);

  const setMaterialsEnabled = useCallback((enabled: boolean) => {
    writeMaterialsEnabled(enabled);
    setMaterialsEnabledState(enabled);
  }, []);

  // Another PointHand window changed the choice.
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === null || e.key === THEME_PREFERENCE_KEY)
        setPreference(readThemePreference());
      if (e.key === null || e.key === MATERIALS_KEY)
        setMaterialsEnabledState(readMaterialsEnabled());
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

  // Native title bar, caption buttons and backdrop follow the chosen theme.
  useEffect(() => {
    if (forceMode) return;
    void Promise.resolve()
      .then(() =>
        getCurrentWindow().setTheme?.(
          preference === 'system' ? null : preference,
        ),
      )
      .catch(() => {
        // Not running inside a PointHand window (browser preview).
      });
  }, [preference, forceMode]);

  // Backdrop. Contrast themes always get solid surfaces.
  useEffect(() => {
    if (forceMode || !requestedMaterial) return;
    let cancelled = false;
    const allowed = materialsEnabled && mode !== 'highContrast';
    void applyWindowMaterial(requestedMaterial, allowed).then((m) => {
      if (cancelled) return;
      setMaterial(m);
      const root = document.documentElement;
      if (m === 'none') delete root.dataset.material;
      else root.dataset.material = m;
    });
    return () => {
      cancelled = true;
    };
  }, [requestedMaterial, materialsEnabled, mode, forceMode]);

  const value = useMemo<ThemeState>(
    () => ({
      preference,
      mode,
      reducedMotion: system.reducedMotion,
      setPreference: choosePreference,
      materialsEnabled,
      setMaterialsEnabled,
      material,
    }),
    [
      preference,
      mode,
      system.reducedMotion,
      choosePreference,
      materialsEnabled,
      setMaterialsEnabled,
      material,
    ],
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
    materialsEnabled: readMaterialsEnabled(),
    setMaterialsEnabled: writeMaterialsEnabled,
    material: 'none',
  };
}
