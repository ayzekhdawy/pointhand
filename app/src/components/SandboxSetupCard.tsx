// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import { invoke } from '@tauri-apps/api/core';
import { useI18n } from '../i18n';

/**
 * Static setup-guidance card rendered when the `/search` pre-flight probe
 * reports that the sandbox containers are not running. Not a generic error
 * bubble: styled as a warning/setup prompt with a code snippet for the
 * start command.
 */
export function SandboxSetupCard() {
  const { t } = useI18n();
  const SETUP_URL =
    'https://github.com/ayzekhdawy/pointhand#search-sandbox-setup';

  const handleOpenGuide = () => {
    void invoke('open_url', { url: SETUP_URL });
  };

  return (
    <div
      data-testid="sandbox-setup-card"
      className="flex items-stretch gap-3 px-1 py-2 rounded-md bg-white/[0.025]"
    >
      <div
        data-warning-bar
        className="w-[2.5px] rounded-sm flex-shrink-0 self-stretch min-h-[36px]"
        style={{ background: 'var(--ph-color-warning)' }}
      />
      <div>
        <p className="text-[12.5px] font-[590] text-white/[0.82] leading-snug tracking-[-0.01em]">
          {t('sandbox.offline')}
        </p>
        <p className="text-[11.5px] text-white/[0.38] leading-snug mt-0.5">
          {t('sandbox.howto')
            .split(/(\{cmd\}|\{folder\}|\{guide\})/)
            .map((part) =>
              part === '{cmd}' ? (
                <code key={part} className="text-white/50 bg-white/[0.06] px-1 rounded text-[11px]">docker compose up -d</code>
              ) : part === '{folder}' ? (
                <code key={part} className="text-white/50 bg-white/[0.06] px-1 rounded text-[11px]">sandbox/</code>
              ) : part === '{guide}' ? (
                <button
                  key={part}
                  type="button"
                  onClick={handleOpenGuide}
                  className="text-white/50 underline decoration-white/20 underline-offset-2 hover:text-white/70 transition-colors cursor-pointer"
                >
                  {t('sandbox.guide')}
                </button>
              ) : (
                part
              ),
            )}
        </p>
      </div>
    </div>
  );
}
