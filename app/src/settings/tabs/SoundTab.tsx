// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Sound tab - notification sound and TTS voice settings.
 */

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section, NumberSlider } from '../components';
import { SaveField } from '../components/SaveField';
import { configHelp } from '../configHelpers';
import styles from '../../styles/settings.module.css';
import type { RawAppConfig } from '../types';
import { VoiceSection } from './VoiceSection';
import { type MessageKey, useI18n } from '../../i18n';

type NotificationSound = 'system' | 'custom' | 'none';

const NOTIFICATION_OPTIONS: NotificationSound[] = ['system', 'custom', 'none'];
const NOTIFICATION_LABELS: Record<NotificationSound, MessageKey> = {
  system: 'sound.notify.system',
  custom: 'sound.notify.custom',
  none: 'sound.notify.none',
};

interface SoundTabProps {
  config: RawAppConfig;
  resyncToken: number;
  onSaved: (next: RawAppConfig) => void;
}

export function SoundTab({ config, resyncToken, onSaved }: SoundTabProps) {
  const { t } = useI18n();
  const [ttsVoices, setTtsVoices] = useState<
    { name: string; ShortName: string; Locale: string; gender: string }[]
  >([]);
  const [notificationSound, setNotificationSound] =
    useState<NotificationSound>('system');

  useEffect(() => {
    async function loadVoices() {
      try {
        const voices = await invoke<
          Array<{ name: string; ShortName: string; Locale: string; gender: string }>
        >('tts_list_voices');
        setTtsVoices(voices);
      } catch {
        // TTS not available
      }
    }
    void loadVoices();

    async function loadNotificationSetting() {
      try {
        const settings = await invoke<Record<string, string>>('get_settings');
        if (settings['notification_sound']) {
          setNotificationSound(settings['notification_sound'] as NotificationSound);
        }
      } catch {
        // use default
      }
    }
    void loadNotificationSetting();
  }, []);

  async function saveNotificationSound(value: NotificationSound) {
    setNotificationSound(value);
    try {
      await invoke('set_setting', {
        key: 'notification_sound',
        value,
      });
    } catch {
      // ignore
    }
  }

  const voicesByLocale = ttsVoices.reduce<
    Record<string, typeof ttsVoices>
  >((acc, v) => {
    const locale = v.Locale;
    if (!acc[locale]) acc[locale] = [];
    acc[locale].push(v);
    return acc;
  }, {});
  const sortedLocales = Object.keys(voicesByLocale).sort();

  return (
    <>
      <Section heading={t('sound.notifications')}>
        <div className={styles.row}>
          <div className={styles.rowLabelGroup}>
            <span className={styles.rowLabel}>{t('sound.notifySound')}</span>
          </div>
          <div className={styles.rowControl}>
            <select
              className={styles.dropdown}
              value={notificationSound}
              aria-label={t('sound.notifySound')}
              onChange={(e) =>
                saveNotificationSound(e.target.value as NotificationSound)
              }
            >
              {NOTIFICATION_OPTIONS.map((opt) => (
                <option key={opt} value={opt}>
                  {t(NOTIFICATION_LABELS[opt])}
                </option>
              ))}
            </select>
          </div>
        </div>
      </Section>

      <Section heading={t('sound.tts')}>
        <SaveField
          section="tts"
          fieldKey="voice"
          label={t('sound.voice')}
          helper={t(configHelp('tts', 'voice'))}
          initialValue={config.tts.voice}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue, errored) =>
            sortedLocales.length > 0 ? (
              <select
                className={styles.dropdown}
                value={value}
                aria-label={t('sound.ttsVoice')}
                onChange={(e) => setValue(e.target.value)}
              >
                {sortedLocales.map((locale) => (
                  <optgroup key={locale} label={locale}>
                    {voicesByLocale[locale].map((v) => (
                      <option key={v.ShortName} value={v.ShortName}>
                        {v.ShortName} ({v.gender})
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
            ) : (
              <input
                type="text"
                className={`${styles.input} ${errored ? styles.inputError : ''}`}
                value={value}
                onChange={(e) => setValue(e.target.value)}
                aria-label={t('sound.ttsVoice')}
                spellCheck={false}
              />
            )
          }
        />
        <SaveField
          section="tts"
          fieldKey="rate"
          label={t('sound.speed')}
          helper={t(configHelp('tts', 'rate'))}
          initialValue={config.tts.rate}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider
              value={value}
              min={-50}
              max={50}
              unit=""
              onChange={setValue}
              ariaLabel={t('sound.ttsSpeed')}
            />
          )}
        />
        <SaveField
          section="tts"
          fieldKey="pitch"
          label={t('sound.pitch')}
          helper={t(configHelp('tts', 'pitch'))}
          initialValue={config.tts.pitch}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider
              value={value}
              min={-50}
              max={50}
              unit=""
              onChange={setValue}
              ariaLabel={t('sound.ttsPitch')}
            />
          )}
        />
      </Section>
      <VoiceSection />
    </>
  );
}