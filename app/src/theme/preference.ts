// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * The user's appearance choice. Stored in localStorage (both PointHand
 * windows share it, and the `storage` event keeps them in sync).
 */

export type ThemePreference = 'system' | 'light' | 'dark';

export const THEME_PREFERENCE_KEY = 'pointhand.theme';

export function readThemePreference(): ThemePreference {
  try {
    const v = localStorage.getItem(THEME_PREFERENCE_KEY);
    return v === 'light' || v === 'dark' ? v : 'system';
  } catch {
    return 'system';
  }
}

export function writeThemePreference(pref: ThemePreference): void {
  try {
    if (pref === 'system') localStorage.removeItem(THEME_PREFERENCE_KEY);
    else localStorage.setItem(THEME_PREFERENCE_KEY, pref);
  } catch {
    // Storage unavailable: the choice lasts for this session only.
  }
}
