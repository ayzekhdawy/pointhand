// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Window backdrops (Mica for Settings, Acrylic for the ask bar and minibar).
 * The Rust side decides what Windows can draw well and returns it; the page
 * then sets data-material on <html> so surfaces turn translucent. Anything
 * else keeps the solid token surface.
 */

import { invoke } from '@tauri-apps/api/core';

export type WindowMaterial = 'mica' | 'acrylic' | 'none';

export const MATERIALS_KEY = 'pointhand.materials';

/** Whether the user allows Mica/Acrylic (default yes). */
export function readMaterialsEnabled(): boolean {
  try {
    return localStorage.getItem(MATERIALS_KEY) !== 'off';
  } catch {
    return true;
  }
}

export function writeMaterialsEnabled(enabled: boolean): void {
  try {
    if (enabled) localStorage.removeItem(MATERIALS_KEY);
    else localStorage.setItem(MATERIALS_KEY, 'off');
  } catch {
    // Storage unavailable: lasts for this session only.
  }
}

/** Asks the window to draw a backdrop and returns what it actually draws. */
export async function applyWindowMaterial(
  material: Exclude<WindowMaterial, 'none'>,
  enabled: boolean,
): Promise<WindowMaterial> {
  try {
    const result = await invoke<WindowMaterial | undefined>(
      'apply_window_material',
      {
        material,
        enabled,
      },
    );
    return result === 'mica' || result === 'acrylic' ? result : 'none';
  } catch {
    return 'none';
  }
}
