// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Settings panel type definitions.
 *
 * These mirror the Rust `AppConfig` schema (snake_case) so the
 * frontend can pass values straight through `set_config_field`
 * without an intermediate camelCase translation.
 */

import type { MessageKey } from '../i18n';

export interface RawAppConfig {
  inference: {
    ollama_url: string;
    keep_warm_inactivity_minutes: number;
    num_ctx: number;
  };
  prompt: {
    system: string;
  };
  window: {
    overlay_width: number;
    max_chat_height: number;
    max_images: number;
  };
  quote: {
    max_display_lines: number;
    max_display_chars: number;
    max_context_length: number;
  };
  search: {
    searxng_url: string;
    reader_url: string;
    max_iterations: number;
    top_k_urls: number;
    searxng_max_results: number;
    search_timeout_s: number;
    reader_per_url_timeout_s: number;
    reader_batch_timeout_s: number;
    judge_timeout_s: number;
    router_timeout_s: number;
  };
  gateway: {
    enabled: boolean;
    port: number;
  };
  tts: {
    voice: string;
    rate: number;
    pitch: number;
  };
  agent: {
    provider: string;
    model: string;
    base_url: string;
    /** "fast" | "balanced" | "economy" */
    speed?: string;
    /** "instant" | "fast" | "followable" */
    mouse_speed?: string;
    custom_instructions?: string;
    keep_focus?: boolean;
  };
  debug: {
    search_trace_enabled: boolean;
  };
}

/** Tagged union returned by the Rust `set_config_field` command on failure. */
export type ConfigError =
  | { kind: 'seed_failed'; path: string; source: string }
  | { kind: 'io_error'; path: string; source: string }
  | { kind: 'unknown_section'; section: string }
  | { kind: 'unknown_field'; section: string; key: string }
  | { kind: 'type_mismatch'; section: string; key: string; message: string }
  | { kind: 'parse'; path: string; message: string };

/** Recovery marker payload returned by `get_corrupt_marker`. */
export interface CorruptMarker {
  path: string;
  ts: number;
}

/** Identifier for the active Settings tab. */
export type SettingsTabId =
  | 'general'
  | 'search'
  | 'display'
  | 'agent'
  | 'memory'
  | 'gateway'
  | 'integrations'
  | 'shell'
  | 'fullaccess'
  | 'phones'
  | 'developer'
  | 'sound'
  | 'about';

type Translate = (
  key: MessageKey,
  vars?: Record<string, string | number>,
) => string;

export function describeConfigError(err: unknown, t: Translate): string {
  if (typeof err !== 'object' || err === null) {
    return t('settings.error.retry');
  }
  const e = err as Partial<ConfigError> & { kind?: string; message?: string };
  switch (e.kind) {
    case 'io_error':
      return t('settings.error.io', {
        source: e.source ?? t('settings.error.ioFallback'),
      });
    case 'unknown_section':
      return t('settings.error.unknownSection', { section: String(e.section) });
    case 'unknown_field':
      return t('settings.error.unknownField', {
        field: `${e.section}.${e.key}`,
      });
    case 'type_mismatch':
      return e.message ?? t('settings.error.typeMismatch');
    case 'parse':
      return t('settings.error.parse');
    case 'seed_failed':
      return t('settings.error.seed', { source: e.source ?? '' });
    default:
      return typeof e.message === 'string'
        ? e.message
        : t('settings.error.generic');
  }
}