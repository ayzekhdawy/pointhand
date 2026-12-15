// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import {
  Button,
  Dropdown,
  Field,
  Input,
  MessageBar,
  MessageBarActions,
  MessageBarBody,
  MessageBarTitle,
  Option,
  Spinner,
  Switch,
} from '@fluentui/react-components';
import { DismissRegular, MicRegular, SendRegular } from '@fluentui/react-icons';
import type { Story } from '@ladle/react';
import { AppearanceSetting } from '../../settings/components/AppearanceSetting';
import { ThemeColumns } from './ThemeColumns';

export default { title: 'Controls' };

const stack = { display: 'flex', flexDirection: 'column' as const, gap: 12 };

export const FluentControls: Story = () => (
  <ThemeColumns>
    <div style={stack}>
      <div style={{ display: 'flex', gap: 8 }}>
        <Button appearance="primary" icon={<SendRegular />}>
          Send
        </Button>
        <Button icon={<MicRegular />}>Talk</Button>
        <Button
          appearance="subtle"
          icon={<DismissRegular />}
          aria-label="Close"
        />
      </div>
      <Field label="Ask PointHand">
        <Input placeholder="Not Defteri'ni aç ve merhaba yaz" />
      </Field>
      <Field label="Model">
        <Dropdown placeholder="Choose a model">
          <Option>Local (Ollama)</Option>
          <Option>Cloud</Option>
        </Dropdown>
      </Field>
      <Switch label="Start with Windows" defaultChecked />
      <Spinner size="tiny" label="Working…" />
    </div>
  </ThemeColumns>
);

export const ErrorStates: Story = () => (
  <ThemeColumns>
    <div style={stack}>
      <MessageBar intent="error">
        <MessageBarBody>
          <MessageBarTitle>Can't reach the model</MessageBarTitle>
          Check that Ollama is running.
        </MessageBarBody>
        <MessageBarActions>
          <Button size="small">Try again</Button>
        </MessageBarActions>
      </MessageBar>
      <MessageBar intent="warning">
        <MessageBarBody>
          That window runs as administrator, so PointHand won't control it.
        </MessageBarBody>
      </MessageBar>
      <MessageBar intent="success">
        <MessageBarBody>Done.</MessageBarBody>
      </MessageBar>
    </div>
  </ThemeColumns>
);

export const Appearance: Story = () => (
  <ThemeColumns>
    <AppearanceSetting />
  </ThemeColumns>
);
