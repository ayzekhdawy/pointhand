// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Catalogue helper: renders the same content once per theme, side by side,
 * so reviewers and screenshot tests see every mode at once.
 */

import type { ReactNode } from 'react';
import { PointHandThemeProvider } from '../PointHandThemeProvider';
import type { ThemeMode } from '../cssVariables';

const MODES: { mode: ThemeMode; label: string }[] = [
  { mode: 'light', label: 'Light' },
  { mode: 'dark', label: 'Dark' },
  { mode: 'highContrast', label: 'High contrast' },
];

export function ThemeColumns({ children }: { children: ReactNode }) {
  return (
    <div
      style={{
        display: 'grid',
        gridTemplateColumns: 'repeat(3, minmax(280px, 1fr))',
        gap: 12,
      }}
    >
      {MODES.map(({ mode, label }) => (
        <PointHandThemeProvider key={mode} forceMode={mode}>
          <div
            data-testid={'theme-' + mode}
            style={{ padding: 16, borderRadius: 8, minHeight: '100%' }}
          >
            <div
              style={{
                font: '600 12px/16px var(--ph-font-text)',
                opacity: 0.7,
                marginBottom: 12,
              }}
            >
              {label}
            </div>
            {children}
          </div>
        </PointHandThemeProvider>
      ))}
    </div>
  );
}
