// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Theme choice: follow Windows (default), or always light / dark. A Windows
 * contrast theme always wins, and the row says so.
 */

import { Radio, RadioGroup, Switch } from '@fluentui/react-components';
import { SettingRow } from '.';
import { usePointHandTheme, type ThemePreference } from '../../theme';

const OPTIONS: { value: ThemePreference; label: string }[] = [
  { value: 'system', label: 'Same as Windows' },
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
];

export function AppearanceSetting() {
  const {
    preference,
    mode,
    setPreference,
    materialsEnabled,
    setMaterialsEnabled,
  } = usePointHandTheme();
  const helper =
    mode === 'highContrast'
      ? 'A Windows contrast theme is on, so PointHand uses its colours.'
      : 'Choose how PointHand looks. "Same as Windows" follows your Windows colour mode.';
  return (
    <>
      <SettingRow label="Theme" helper={helper} vertical>
        <RadioGroup
          layout="horizontal"
          aria-label="Theme"
          value={preference}
          onChange={(_e, data) => setPreference(data.value as ThemePreference)}
        >
          {OPTIONS.map((o) => (
            <Radio key={o.value} value={o.value} label={o.label} />
          ))}
        </RadioGroup>
      </SettingRow>
      <SettingRow
        label="Transparency effects"
        helper="Mica and Acrylic backgrounds on Windows 11. They also need Transparency effects on in Windows settings. Turn this off if a window flickers."
      >
        <Switch
          aria-label="Transparency effects"
          checked={materialsEnabled}
          onChange={(_e, data) => setMaterialsEnabled(data.checked)}
        />
      </SettingRow>
    </>
  );
}
