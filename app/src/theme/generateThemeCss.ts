// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Renders `theme.css` from the tokens. Run `bun run theme:css` after
 * changing tokens; a unit test fails when the checked-in file is stale.
 */

import { cssVariables, type ThemeMode } from './cssVariables';

const NL = '\n';

const block = (selectors: string[], mode: ThemeMode) =>
  selectors.join(',' + NL) +
  ' {' +
  NL +
  Object.entries(cssVariables(mode))
    .map(([k, v]) => '  ' + k + ': ' + v + ';')
    .join(NL) +
  NL +
  '}' +
  NL;

export function generateThemeCss(): string {
  return [
    '/* SPDX-License-Identifier: Apache-2.0 */',
    '/* Generated from src/theme/tokens.ts by bun run theme:css. Do not edit by hand. */',
    '',
    block([':root', "[data-theme='dark']"], 'dark'),
    block(["[data-theme='light']"], 'light'),
    block(["[data-theme='highContrast']"], 'highContrast'),
    "[data-theme='light'] {",
    '  color-scheme: light;',
    '}',
    '',
    ':root,',
    "[data-theme='dark'],",
    "[data-theme='highContrast'] {",
    '  color-scheme: dark;',
    '}',
    '',
    '/* Windows "Animation effects" off: no motion beyond instant state changes. */',
    '@media (prefers-reduced-motion: reduce) {',
    '  *,',
    '  *::before,',
    '  *::after {',
    '    animation-duration: 0.01ms !important;',
    '    animation-iteration-count: 1 !important;',
    '    transition-duration: 0.01ms !important;',
    '    scroll-behavior: auto !important;',
    '  }',
    '}',
    '',
  ].join(NL);
}
