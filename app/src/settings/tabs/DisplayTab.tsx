// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Display tab - window dimensions and quoted-text preview limits.
 */

import { Section, NumberSlider, NumberStepper } from '../components';
import { AppearanceSetting } from '../components/AppearanceSetting';
import { SaveField } from '../components/SaveField';
import { configHelp } from '../configHelpers';
import type { RawAppConfig } from '../types';
import { useI18n } from '../../i18n';

interface DisplayTabProps {
  config: RawAppConfig;
  resyncToken: number;
  onSaved: (next: RawAppConfig) => void;
}

export function DisplayTab({ config, resyncToken, onSaved }: DisplayTabProps) {
  const { t } = useI18n();
  return (
    <>
      <Section heading={t('display.appearance')}>
        <AppearanceSetting />
      </Section>

      <Section heading={t('display.window')}>
        <SaveField
          section="window"
          fieldKey="overlay_width"
          label={t('display.overlayWidth')}
          helper={t(configHelp('window', 'overlay_width'))}
          initialValue={config.window.overlay_width}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider
              value={value}
              min={200}
              max={2000}
              step={10}
              unit="px"
              onChange={setValue}
              ariaLabel={t('display.overlayWidth')}
            />
          )}
        />
        <SaveField
          section="window"
          fieldKey="max_chat_height"
          label={t('display.maxChatHeight')}
          helper={t(configHelp('window', 'max_chat_height'))}
          initialValue={config.window.max_chat_height}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider
              value={value}
              min={200}
              max={2000}
              step={10}
              unit="px"
              onChange={setValue}
              ariaLabel={t('display.maxChatHeight')}
            />
          )}
        />
      </Section>

      <Section heading={t('display.input')}>
        <SaveField
          section="window"
          fieldKey="max_images"
          label={t('display.maxImages')}
          helper={t(configHelp('window', 'max_images'))}
          initialValue={config.window.max_images}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper
              value={value}
              min={1}
              max={20}
              onChange={setValue}
              ariaLabel={t('display.maxImages')}
            />
          )}
        />
        <SaveField
          section="quote"
          fieldKey="max_display_lines"
          label={t('display.maxLines')}
          helper={t(configHelp('quote', 'max_display_lines'))}
          initialValue={config.quote.max_display_lines}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper
              value={value}
              min={1}
              max={100}
              onChange={setValue}
              ariaLabel={t('display.maxLines')}
            />
          )}
        />
        <SaveField
          section="quote"
          fieldKey="max_display_chars"
          label={t('display.maxChars')}
          helper={t(configHelp('quote', 'max_display_chars'))}
          initialValue={config.quote.max_display_chars}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper
              value={value}
              min={1}
              max={10000}
              step={50}
              onChange={setValue}
              ariaLabel={t('display.maxChars')}
            />
          )}
        />
        <SaveField
          section="quote"
          fieldKey="max_context_length"
          label={t('display.maxContext')}
          helper={t(configHelp('quote', 'max_context_length'))}
          initialValue={config.quote.max_context_length}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper
              value={value}
              min={1}
              max={65536}
              step={256}
              onChange={setValue}
              ariaLabel={t('display.maxContext')}
            />
          )}
        />
      </Section>
    </>
  );
}
