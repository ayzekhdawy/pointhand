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

export const MAX_INSTRUCTIONS = 4000;

const MODEL_SPEEDS: { id: string; title: string; detail: string }[] = [
  { id: 'fast', title: 'Fast', detail: 'Smaller screenshots, less thinking per step. Quickest answers.' },
  { id: 'balanced', title: 'Balanced', detail: 'Full-size screenshots. Best accuracy for most tasks.' },
  { id: 'economy', title: 'Economy', detail: 'Smallest screenshots and least thinking. Lowest cost.' },
];

const MOUSE_SPEEDS: { id: string; title: string; detail: string }[] = [
  { id: 'instant', title: 'Instant', detail: 'The pointer jumps. Fastest.' },
  { id: 'fast', title: 'Fast', detail: 'A short glide.' },
  { id: 'followable', title: 'Followable', detail: 'Slow enough to watch what PointHand does.' },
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
  options: { id: string; title: string; detail: string }[];
  onChange: (next: string) => void;
}) {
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
            aria-label={o.title}
          />
          <span>
            <span className="font-medium">{o.title}</span>{' '}
            <span style={{ color: 'var(--ph-color-text-secondary)' }}>{o.detail}</span>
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
    <Section heading="Speed and behaviour">
      <SaveField
        section="agent"
        fieldKey="speed"
        label="Model speed"
        helper="Applies to the next task or voice session. The model stays the one you picked."
        vertical
        initialValue={agent.speed ?? 'balanced'}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <Choice name="Model speed" value={value} options={MODEL_SPEEDS} onChange={setValue} />
        )}
      />
      <SaveField
        section="agent"
        fieldKey="mouse_speed"
        label="Mouse speed"
        helper="Applies at once. The pointer trail is shown at every speed."
        vertical
        initialValue={agent.mouse_speed ?? 'fast'}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <Choice name="Mouse speed" value={value} options={MOUSE_SPEEDS} onChange={setValue} />
        )}
      />
      <SaveField
        section="agent"
        fieldKey="keep_focus"
        label="Keep focus in PointHand"
        helper="While a task runs you can keep typing here: PointHand types and clicks in the background where the app allows it. Off: PointHand may bring the app to the front."
        initialValue={agent.keep_focus ?? false}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <Toggle checked={value} onChange={setValue} ariaLabel="Keep focus in PointHand" />
        )}
      />
      <SaveField
        section="agent"
        fieldKey="custom_instructions"
        label="Custom instructions"
        helper="Added to what PointHand's task model and voice assistant are told, e.g. “Always answer in Turkish.” Safety rules still come first. Applies to the next task or voice session."
        vertical
        initialValue={agent.custom_instructions ?? ''}
        resyncToken={resyncToken}
        onSaved={onSaved}
        render={(value, setValue) => (
          <div className="flex flex-col gap-1">
            <textarea
              aria-label="Custom instructions"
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
                Preview the final prompt
              </button>
            </div>
          </div>
        )}
      />
      {preview ? (
        <div aria-label="Prompt preview" className="flex flex-col gap-1 text-xs">
          <span className="font-medium">Task model</span>
          <pre className="whitespace-pre-wrap max-h-48 overflow-auto p-2 rounded-md border border-surface-border">{preview.worker}</pre>
          <span className="font-medium">Voice assistant</span>
          <pre className="whitespace-pre-wrap max-h-48 overflow-auto p-2 rounded-md border border-surface-border">{preview.voice}</pre>
        </div>
      ) : null}
    </Section>
  );
}
