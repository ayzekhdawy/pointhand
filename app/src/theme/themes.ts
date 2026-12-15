// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Fluent UI React v9 themes built from the PointHand tokens.
 * Theming docs: https://react.fluentui.dev/?path=/docs/concepts-developer-theming--docs
 */

import {
  createDarkTheme,
  createHighContrastTheme,
  createLightTheme,
  type Theme,
} from '@fluentui/react-components';
import type { ThemeMode } from './cssVariables';
import { brandRamp, durations, easing, fontFamily, radii } from './tokens';

function withPointHandTokens(theme: Theme): Theme {
  return {
    ...theme,
    fontFamilyBase: fontFamily.text,
    fontFamilyMonospace: fontFamily.mono,
    borderRadiusSmall: radii.small + 'px',
    borderRadiusMedium: radii.small + 'px',
    borderRadiusLarge: radii.medium + 'px',
    borderRadiusXLarge: radii.large + 'px',
    durationFaster: durations.fast + 'ms',
    durationFast: durations.fast + 'ms',
    durationNormal: durations.normal + 'ms',
    durationGentle: durations.slow + 'ms',
    durationSlow: durations.slower + 'ms',
    curveDecelerateMax: easing.decelerate,
    curveAccelerateMax: easing.accelerate,
    curveEasyEase: easing.standard,
  };
}

const dark = createDarkTheme(brandRamp);
// Fluent's recommendation for dark themes: brighter brand foreground for contrast.
const darkTheme: Theme = withPointHandTokens({
  ...dark,
  colorBrandForeground1: brandRamp[120],
  colorBrandForeground2: brandRamp[130],
  colorBrandForegroundLink: brandRamp[130],
});

export const pointhandThemes: Record<ThemeMode, Theme> = {
  light: withPointHandTokens(createLightTheme(brandRamp)),
  dark: darkTheme,
  highContrast: withPointHandTokens(createHighContrastTheme()),
};
