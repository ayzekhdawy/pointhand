// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Automated accessibility check (axe-core) for the PointHand surfaces built on
 * the design system, in every theme. Colour contrast is covered by the token
 * contrast tests, because jsdom cannot compute rendered colours.
 */
import { render } from '@testing-library/react';
import axe from 'axe-core';
import type { ReactNode } from 'react';
import { describe, expect, it } from 'vitest';
import { AgentIndicator } from '../components/AgentIndicator';
import { ErrorCard } from '../components/ErrorCard';
import { ShortcutsDialog } from '../components/ShortcutsDialog';
import { I18nProvider } from '../i18n';
import { AppearanceSetting } from '../settings/components/AppearanceSetting';
import { PointHandThemeProvider } from '../theme';

async function violations(
  ui: ReactNode,
  mode: 'light' | 'dark' | 'highContrast',
) {
  const { unmount } = render(
    <PointHandThemeProvider forceMode={mode}>
      <I18nProvider>
        <main>{ui}</main>
      </I18nProvider>
    </PointHandThemeProvider>,
  );
  const result = await axe.run(document.body, {
    rules: { 'color-contrast': { enabled: false }, region: { enabled: false } },
  });
  unmount();
  return result.violations.map(
    (v) => v.id + ': ' + v.nodes.map((n) => n.html).join(' | '),
  );
}

const noop = () => {};
const surfaces: [string, ReactNode][] = [
  [
    'agent indicator with confirmation',
    <AgentIndicator
      key="a"
      isActive
      status="waiting_confirmation"
      lastAction="click"
      reasoning="Open the file menu"
      pendingConfirmation={{
        action_id: '1',
        action: 'type',
        description: 'Type into Mail',
      }}
      onStop={noop}
      onConfirm={noop}
      onReject={noop}
    />,
  ],
  ['shortcuts dialog', <ShortcutsDialog key="s" open onClose={noop} />],
  ['appearance settings', <AppearanceSetting key="p" />],
  [
    'error card',
    <ErrorCard
      key="e"
      kind="NotRunning"
      message={'Model is not running\nStart it and try again.'}
    />,
  ],
];

describe('accessibility (axe)', () => {
  for (const mode of ['light', 'dark', 'highContrast'] as const) {
    for (const [name, ui] of surfaces) {
      it(name + ' in ' + mode, async () => {
        expect(await violations(ui, mode)).toEqual([]);
      });
    }
  }
});
