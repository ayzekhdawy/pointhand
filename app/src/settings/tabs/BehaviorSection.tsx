// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Settings → Agent → Speed and behaviour: model speed, mouse speed, keep
 * focus in PointHand, and custom instructions with a preview of the final
 * prompts. Stored in config.toml [agent].
 */

import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

import { Section, Toggle } from '../components';
import { SaveField } from '../components/SaveField';
import type { RawAppConfig } from '../types';
import { type MessageKey, useI18n } from '../../i18n';

export const MAX_INSTRUCTIONS = 4000;

type Option = { id: string; title: MessageKey; detail: MessageKey };

const MODEL_SPEEDS: Option[] = [
  { id: 'fast', title: 'behavior.speed.fast', detail: 'behavior.speed.fastDetail' },
  { id: 'balanced', title: 'behavior.speed.balanced', detail: 'behavior.speed.balancedDetail' },
  { id: 'economy', title: 'behavior.speed.economy', detail: 'behavior.speed.economyDetail' },
];

const MOUSE_SPEEDS: Option[] = [
  { id: 'instant', title: 'behavior.mouse.instant', detail: 'behavior.mouse.instantDetail' },
  { id: 'fast', title: 'behavior.mouse.fast', detail: 'behavior.mouse.fastDetail' },
  { id: 'followable', title: 'behavior.mouse.followable', detail: 'behavior.mouse.followableDetail' },
];

interface PromptPreview {
  worker: string;
  voice: string;
}

function Choice({
  name,
  value,
  options,
  onChange,
}: {
  name: string;
  value: string;
  options: Option[];
  onChange: (next: string) => void;
}) {
  const { t } = useI18n();
  return (
    <div role="radiogroup" aria-label={name} className="flex flex-col gap-1">
      {options.map((o) => (
        <label key={o.id} className="flex items-start gap-2 text-xs cursor-pointer">
          <input
            type="radio"
            name={name}
            value={o.id}
            checked={value === o.id}
            onChange={() => onChange(o.id)}
            aria-label={t(o.title)}
          />
          <span>
            <span className="font-medium">{t(o.title)}</span>{' '}
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>{t(o.detail)}</span>
          </span>
        </label>
      ))}
    </div>
  );
}

interface BehaviorSectionProps {
  config: RawAppConfig;
  resyncToken: number;
  onSaved: (next: RawAppConfig) => void;
}

export function BehaviorSection({ config, resyncToken, onSaved }: BehaviorSectionProps) {
  const { t } = useI18n();
  const agent = config.agent ?? ({} as RawAppConfig['agent']);
  const [preview, setPreview] = useState<PromptPreview | null>(null);

  async function showPreview() {
    try {
      setPreview(await invoke<PromptPreview>('preview_system_prompts'));
    } catch {
      setPreview(null);
    }
  }

  return (
    <Section heading={t('behavior.heading')}>
      <SaveField
        section="agent"
        fieldKey="speed"
        label={t('behavior.modelSpeed')}
        helper={t('behavior.modelSpeedHelp')}
        vertical
        initialValue={agent.speed ?? 'balanced'}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <Choice name={t('behavior.modelSpeed')} value={value} options={MODEL_SPEEDS} onChange={setValue} />
        )}
      />
      <SaveField
        section="agent"
        fieldKey="mouse_speed"
        label={t('behavior.mouseSpeed')}
        helper={t('behavior.mouseSpeedHelp')}
        vertical
        initialValue={agent.mouse_speed ?? 'fast'}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <Choice name={t('behavior.mouseSpeed')} value={value} options={MOUSE_SPEEDS} onChange={setValue} />
        )}
      />
      <SaveField
        section="agent"
        fieldKey="keep_focus"
        label={t('behavior.keepFocus')}
        helper={t('behavior.keepFocusHelp')}
        initialValue={agent.keep_focus ?? false}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <Toggle checked={value} onChange={setValue} ariaLabel={t('behavior.keepFocus')} />
        )}
      />
      <SaveField
        section="agent"
        fieldKey="custom_instructions"
        label={t('behavior.custom')}
        helper={t('behavior.customHelp')}
        vertical
        initialValue={agent.custom_instructions ?? ''}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <div className="flex flex-col gap-1">
            <textarea
              aria-label={t('behavior.custom')}
              value={value}
              maxLength={MAX_INSTRUCTIONS}
              rows={4}
              onChange={(e) => setValue(e.target.value.slice(0, MAX_INSTRUCTIONS))}
              className="px-2 py-1 rounded-md border border-surface-border bg-transparent text-xs"
            />
            <div className="flex items-center justify-between text-xs" style={{ color: 'var(--ph-color-text-secondary)' }}>
              <span>
                {value.length} / {MAX_INSTRUCTIONS}
              </span>
              <button type="button" className="underline cursor-pointer" onClick={() => void showPreview()}>
                {t('behavior.preview')}
              </button>
            </div>
          </div>
        )}
      />
      {preview ? (
        <div aria-label={t('behavior.previewAria')} className="flex flex-col gap-1 text-xs">
          <span className="font-medium">{t('behavior.taskModel')}</span>
          <pre className="whitespace-pre-wrap max-h-48 overflow-auto p-2 rounded-md border border-surface-border">{preview.worker}</pre>
          <span className="font-medium">{t('behavior.voiceAssistant')}</span>
          <pre className="whitespace-pre-wrap max-h-48 overflow-auto p-2 rounded-md border border-surface-border">{preview.voice}</pre>
        </div>
      ) : null}
    </Section>
  );
}
