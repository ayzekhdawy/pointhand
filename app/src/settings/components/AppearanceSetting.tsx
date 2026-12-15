// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Appearance: theme (follow Windows, light, dark), Mica/Acrylic switch and
 * UI language. A Windows contrast theme always wins, and the row says so.
 */

import { Radio, RadioGroup, Switch } from '@fluentui/react-components';
import { SettingRow } from '.';
import { LOCALE_NAMES, useI18n, type LocalePreference } from '../../i18n';
import { usePointHandTheme, type ThemePreference } from '../../theme';

const THEMES: ThemePreference[] = ['system', 'light', 'dark'];
const LOCALES: LocalePreference[] = ['system', 'en', 'tr'];

export function AppearanceSetting() {
  const {
    preference,
    mode,
    setPreference,
    materialsEnabled,
    setMaterialsEnabled,
  } = usePointHandTheme();
  const i18n = useI18n();
  const { t } = i18n;
  const helper =
    mode === 'highContrast'
      ? t('appearance.theme.contrast')
      : t('appearance.theme.help');
  return (
    <>
      <SettingRow label={t('appearance.theme')} helper={helper} vertical>
        <RadioGroup
          layout="horizontal"
          aria-label={t('appearance.theme')}
          value={preference}
          onChange={(_e, data) => setPreference(data.value as ThemePreference)}
        >
          {THEMES.map((v) => (
            <Radio
              key={v}
              value={v}
              label={t(('appearance.theme.' + v) as 'appearance.theme.system')}
            />
          ))}
        </RadioGroup>
      </SettingRow>
      <SettingRow
        label={t('appearance.materials')}
        helper={t('appearance.materials.help')}
      >
        <Switch
          aria-label={t('appearance.materials')}
          checked={materialsEnabled}
          onChange={(_e, data) => setMaterialsEnabled(data.checked)}
        />
      </SettingRow>
      <SettingRow
        label={t('appearance.language')}
        helper={t('appearance.language.help')}
        vertical
      >
        <RadioGroup
          layout="horizontal"
          aria-label={t('appearance.language')}
          value={i18n.preference}
          onChange={(_e, data) =>
            i18n.setPreference(data.value as LocalePreference)
          }
        >
          {LOCALES.map((v) => (
            <Radio
              key={v}
              value={v}
              label={
                v === 'system'
                  ? t('appearance.language.system')
                  : LOCALE_NAMES[v]
              }
            />
          ))}
        </RadioGroup>
      </SettingRow>
    </>
  );
}
