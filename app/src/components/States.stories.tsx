// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Empty, error and confirmation states, so they can be checked in every theme
 * without reproducing them in the app.
 */
import type { Story } from '@ladle/react';
import { AgentIndicator } from './AgentIndicator';
import { ErrorCard } from './ErrorCard';
import { ShortcutsDialog } from './ShortcutsDialog';
import { ThemeColumns } from '../theme/catalog/ThemeColumns';

export default { title: 'States' };

const noop = () => {};

export const Errors: Story = () => (
  <ThemeColumns>
    <div className="flex flex-col gap-3 w-[360px]">
      <ErrorCard
        kind="NotRunning"
        message={'The model is not running\nStart it and try again.'}
      />
      <ErrorCard
        kind="ModelNotFound"
        message={'Model not found\nPick another model in Settings.'}
      />
      <ErrorCard kind="Other" message="Something went wrong" />
    </div>
  </ThemeColumns>
);

export const AgentStates: Story = () => (
  <ThemeColumns>
    <div className="flex flex-col gap-3 w-[420px]">
      {(['capturing', 'executing', 'done', 'error'] as const).map((s) => (
        <AgentIndicator
          key={s}
          isActive
          status={s}
          lastAction="click"
          reasoning="Open the File menu"
          pendingConfirmation={null}
          onStop={noop}
          onConfirm={noop}
          onReject={noop}
        />
      ))}
      <AgentIndicator
        isActive
        status="waiting_confirmation"
        lastAction={null}
        reasoning={null}
        pendingConfirmation={{
          action_id: '1',
          action: 'type',
          description: 'Type the reply into Mail',
        }}
        onStop={noop}
        onConfirm={noop}
        onReject={noop}
      />
    </div>
  </ThemeColumns>
);

export const Shortcuts: Story = () => <ShortcutsDialog open onClose={noop} />;
