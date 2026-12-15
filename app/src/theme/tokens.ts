// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * PointHand design tokens: the single source of truth for colour, type,
 * spacing, radii, elevation and motion. Components use these (through the
 * Fluent theme or the `--ph-*` CSS variables), never raw values.
 *
 * References:
 * - Fluent 2 design language: https://fluent2.microsoft.design/
 * - Windows 11 typography (Segoe UI Variable, type ramp):
 *   https://learn.microsoft.com/windows/apps/design/signature-experiences/typography
 * - Windows 11 geometry (corner radii): https://learn.microsoft.com/windows/apps/design/signature-experiences/geometry
 * - Windows motion timing and easing: https://learn.microsoft.com/windows/apps/design/motion/timing-and-easing
 */

import type { BrandVariants } from '@fluentui/react-components';
import { mix } from './color';

/** Brand colours from the PointHand logo brief. */
export const brand = {
  indigo: '#3B2BE0',
  cyan: '#19D3F0',
  amber: '#FFB020',
  coral: '#FF4D5E',
  dark: '#0E0F1A',
  light: '#F6F7FB',
} as const;

const RAMP_STEPS = [
  10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160,
] as const;

/**
 * Builds Fluent's 16-step brand ramp around one colour. Step 80 is the base
 * (Fluent uses it for primary buttons in light theme); lower steps are mixed
 * toward the brand dark, higher steps toward white.
 */
export function generateBrandRamp(
  base: string,
  dark: string = brand.dark,
): BrandVariants {
  const ramp: Partial<Record<(typeof RAMP_STEPS)[number], string>> = {};
  for (const step of RAMP_STEPS) {
    if (step === 80) ramp[step] = mix(base, base, 0);
    else if (step < 80) ramp[step] = mix(base, dark, ((80 - step) / 70) * 0.88);
    else ramp[step] = mix(base, '#FFFFFF', ((step - 80) / 80) * 0.85);
  }
  return ramp as BrandVariants;
}

export const brandRamp: BrandVariants = generateBrandRamp(brand.indigo);

/** Semantic colours per theme (foreground on the theme's surfaces). */
export const semantic = {
  light: {
    success: '#0E7A3E',
    warning: '#9A5B00',
    danger: '#C4314B',
    info: '#0B6A8C',
  },
  dark: {
    success: '#5EC98A',
    warning: '#FFB020',
    danger: '#FF7A86',
    info: '#19D3F0',
  },
} as const;

/** Segoe UI Variable has optical sizes: Text below 20 px, Display from 20 px. */
export const fontFamily = {
  text: "'Segoe UI Variable Text', 'Segoe UI Variable', 'Segoe UI', system-ui, sans-serif",
  display:
    "'Segoe UI Variable Display', 'Segoe UI Variable', 'Segoe UI', system-ui, sans-serif",
  mono: "'Cascadia Code', 'Cascadia Mono', Consolas, 'Courier New', monospace",
} as const;

/** Windows 11 type ramp (size / line height in px). */
export const typeRamp = {
  caption: { size: 12, lineHeight: 16, weight: 400, family: fontFamily.text },
  body: { size: 14, lineHeight: 20, weight: 400, family: fontFamily.text },
  bodyStrong: {
    size: 14,
    lineHeight: 20,
    weight: 600,
    family: fontFamily.text,
  },
  subtitle: {
    size: 20,
    lineHeight: 28,
    weight: 600,
    family: fontFamily.display,
  },
  title: { size: 28, lineHeight: 36, weight: 600, family: fontFamily.display },
} as const;

/** 4 px grid. `spacing.s3` = 12 px. */
export const spacing = {
  none: 0,
  s1: 4,
  s2: 8,
  s3: 12,
  s4: 16,
  s5: 20,
  s6: 24,
  s8: 32,
  s10: 40,
  s12: 48,
} as const;

/** Corner radii: controls 4, cards and flyouts 8, large surfaces 12, windows 8. */
export const radii = {
  small: 4,
  medium: 8,
  large: 12,
  window: 8,
  circular: 9999,
} as const;

/** Elevation levels (Fluent shadow ramp). Values are CSS box-shadows. */
export const elevation = {
  dark: {
    2: '0 0 2px rgba(0,0,0,0.24), 0 1px 2px rgba(0,0,0,0.28)',
    4: '0 0 2px rgba(0,0,0,0.24), 0 2px 4px rgba(0,0,0,0.28)',
    8: '0 0 2px rgba(0,0,0,0.24), 0 4px 8px rgba(0,0,0,0.28)',
    16: '0 0 2px rgba(0,0,0,0.24), 0 8px 16px rgba(0,0,0,0.28)',
    28: '0 0 8px rgba(0,0,0,0.24), 0 14px 28px rgba(0,0,0,0.28)',
    64: '0 0 8px rgba(0,0,0,0.24), 0 32px 64px rgba(0,0,0,0.28)',
  },
  light: {
    2: '0 0 2px rgba(0,0,0,0.12), 0 1px 2px rgba(0,0,0,0.14)',
    4: '0 0 2px rgba(0,0,0,0.12), 0 2px 4px rgba(0,0,0,0.14)',
    8: '0 0 2px rgba(0,0,0,0.12), 0 4px 8px rgba(0,0,0,0.14)',
    16: '0 0 2px rgba(0,0,0,0.12), 0 8px 16px rgba(0,0,0,0.14)',
    28: '0 0 8px rgba(0,0,0,0.12), 0 14px 28px rgba(0,0,0,0.14)',
    64: '0 0 8px rgba(0,0,0,0.12), 0 32px 64px rgba(0,0,0,0.14)',
  },
} as const;

/** Windows motion durations in ms. */
export const durations = {
  fast: 83,
  normal: 167,
  slow: 250,
  slower: 333,
} as const;

/** Windows easing curves. */
export const easing = {
  /** Fast Out, Slow In: elements entering or moving into view. */
  decelerate: 'cubic-bezier(0, 0, 0, 1)',
  /** Slow Out, Fast In: elements leaving. */
  accelerate: 'cubic-bezier(1, 0, 1, 1)',
  /** Point to point: on-screen moves and resizes. */
  standard: 'cubic-bezier(0.55, 0.55, 0, 1)',
  linear: 'linear',
} as const;
