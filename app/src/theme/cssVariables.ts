// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * The `--ph-*` CSS custom properties for each theme. CSS files and Tailwind
 * utilities read colours only through these, so a theme switch is one
 * attribute change on <html>. `--ph-rgb-*` hold bare channels for
 * translucent use: `rgb(var(--ph-rgb-fg) / 0.08)`.
 */

import { rgbChannels } from './color';
import {
  brand,
  brandRamp,
  durations,
  easing,
  elevation,
  fontFamily,
  radii,
  semantic,
} from './tokens';

export type ThemeMode = 'light' | 'dark' | 'highContrast';

interface Palette {
  surfaceBase: string;
  surfaceElevated: string;
  surfaceRaised: string;
  surfaceSunken: string;
  fg: string;
  text: string;
  textSecondary: string;
  accent: string;
  accentStrong: string;
  accentText: string;
  onAccent: string;
  shadow: string;
  success: string;
  warning: string;
  danger: string;
  info: string;
  thinking: string;
  closeHover: string;
  closePressed: string;
}

const palettes: Record<ThemeMode, Palette> = {
  dark: {
    surfaceBase: '#1A1B26',
    surfaceElevated: '#262736',
    surfaceRaised: '#222331',
    surfaceSunken: '#12131C',
    fg: '#FFFFFF',
    text: '#F0F1F7',
    textSecondary: '#9A9CB0',
    accent: brandRamp[90],
    accentStrong: brandRamp[70],
    accentText: brandRamp[130],
    onAccent: '#FFFFFF',
    shadow: '#000000',
    ...semantic.dark,
    thinking: brand.cyan,
    closeHover: '#C42B1C',
    closePressed: '#B22A1A',
  },
  light: {
    surfaceBase: brand.light,
    surfaceElevated: '#FFFFFF',
    surfaceRaised: '#FFFFFF',
    surfaceSunken: '#ECEEF5',
    fg: brand.dark,
    text: brand.dark,
    textSecondary: '#5B5E72',
    accent: brand.indigo,
    accentStrong: brandRamp[60],
    accentText: brand.indigo,
    onAccent: '#FFFFFF',
    shadow: '#000000',
    ...semantic.light,
    thinking: '#0B6A8C',
    closeHover: '#C42B1C',
    closePressed: '#B22A1A',
  },
  // Matches Fluent's high-contrast theme. When Windows contrast themes are on,
  // WebView2 also forces the user's own system colours (forced-colors).
  highContrast: {
    surfaceBase: '#000000',
    surfaceElevated: '#000000',
    surfaceRaised: '#000000',
    surfaceSunken: '#000000',
    fg: '#FFFFFF',
    text: '#FFFFFF',
    textSecondary: '#FFFFFF',
    accent: '#1AEBFF',
    accentStrong: '#1AEBFF',
    accentText: '#FFFF00',
    onAccent: '#000000',
    shadow: '#000000',
    success: '#3FF23F',
    warning: '#FFFF00',
    danger: '#FF8080',
    info: '#1AEBFF',
    thinking: '#1AEBFF',
    closeHover: '#C42B1C',
    closePressed: '#B22A1A',
  },
};

export function paletteFor(mode: ThemeMode): Palette {
  return palettes[mode];
}

export function cssVariables(mode: ThemeMode): Record<string, string> {
  const p = paletteFor(mode);
  const shadows = elevation[mode === 'light' ? 'light' : 'dark'];
  const vars: Record<string, string> = {
    '--ph-color-surface-base': p.surfaceBase,
    '--ph-color-surface-elevated': p.surfaceElevated,
    '--ph-color-surface-sunken': p.surfaceSunken,
    '--ph-color-text': p.text,
    '--ph-color-text-secondary': p.textSecondary,
    '--ph-color-accent': p.accent,
    '--ph-color-accent-strong': p.accentStrong,
    '--ph-color-accent-text': p.accentText,
    '--ph-color-on-accent': p.onAccent,
    '--ph-color-success': p.success,
    '--ph-color-warning': p.warning,
    '--ph-color-danger': p.danger,
    '--ph-color-info': p.info,
    '--ph-color-thinking': p.thinking,
    '--ph-color-close-hover': p.closeHover,
    '--ph-color-close-pressed': p.closePressed,
    '--ph-rgb-fg': rgbChannels(p.fg),
    '--ph-rgb-surface-raised': rgbChannels(p.surfaceRaised),
    '--ph-rgb-text': rgbChannels(p.text),
    '--ph-rgb-text-secondary': rgbChannels(p.textSecondary),
    '--ph-rgb-accent': rgbChannels(p.accent),
    '--ph-rgb-accent-strong': rgbChannels(p.accentStrong),
    '--ph-rgb-shadow': rgbChannels(p.shadow),
    '--ph-rgb-success': rgbChannels(p.success),
    '--ph-rgb-warning': rgbChannels(p.warning),
    '--ph-rgb-danger': rgbChannels(p.danger),
    '--ph-rgb-info': rgbChannels(p.info),
    '--ph-rgb-thinking': rgbChannels(p.thinking),
    '--ph-font-text': fontFamily.text,
    '--ph-font-display': fontFamily.display,
    '--ph-font-mono': fontFamily.mono,
    '--ph-radius-small': radii.small + 'px',
    '--ph-radius-medium': radii.medium + 'px',
    '--ph-radius-large': radii.large + 'px',
    '--ph-radius-window': radii.window + 'px',
    '--ph-duration-fast': durations.fast + 'ms',
    '--ph-duration-normal': durations.normal + 'ms',
    '--ph-duration-slow': durations.slow + 'ms',
    '--ph-duration-slower': durations.slower + 'ms',
    '--ph-ease-decelerate': easing.decelerate,
    '--ph-ease-accelerate': easing.accelerate,
    '--ph-ease-standard': easing.standard,
  };
  for (const [level, value] of Object.entries(shadows))
    vars['--ph-shadow-' + level] = value;
  return vars;
}
