// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Tooltip copy for every user-tunable Settings field.
 *
 * Indexed by the same (section, key) pair the backend's
 * `set_config_field` allowlist uses. Values are i18n keys: pass the result
 * through `t()`.
 */

import type { MessageKey } from '../i18n';

const HELPERS = {
  inference: {
    ollama_url: 'help.inference.ollama_url',
    keep_warm: 'help.inference.keep_warm',
    num_ctx: 'help.inference.num_ctx',
  },
  prompt: {
    system: 'help.prompt.system',
  },
  window: {
    overlay_width: 'help.window.overlay_width',
    max_chat_height: 'help.window.max_chat_height',
    max_images: 'help.window.max_images',
  },
  quote: {
    max_display_lines: 'help.quote.max_display_lines',
    max_display_chars: 'help.quote.max_display_chars',
    max_context_length: 'help.quote.max_context_length',
  },
  search: {
    searxng_url: 'help.search.searxng_url',
    reader_url: 'help.search.reader_url',
    searxng_max_results: 'help.search.searxng_max_results',
    max_iterations: 'help.search.max_iterations',
    top_k_urls: 'help.search.top_k_urls',
    search_timeout_s: 'help.search.search_timeout_s',
    reader_per_url_timeout_s: 'help.search.reader_per_url_timeout_s',
    reader_batch_timeout_s: 'help.search.reader_batch_timeout_s',
    judge_timeout_s: 'help.search.judge_timeout_s',
    router_timeout_s: 'help.search.router_timeout_s',
  },
  gateway: {
    enabled: 'help.gateway.enabled',
    port: 'help.gateway.port',
  },
  tts: {
    voice: 'help.tts.voice',
    rate: 'help.tts.rate',
    pitch: 'help.tts.pitch',
  },
  agent: {
    provider: 'help.agent.provider',
    model: 'help.agent.model',
    base_url: 'help.agent.base_url',
  },
  debug: {
    search_trace_enabled: 'help.debug.search_trace_enabled',
  },
} as const;

export function configHelp<
  S extends keyof typeof HELPERS,
  K extends keyof (typeof HELPERS)[S],
>(section: S, key: K): MessageKey {
  return HELPERS[section][key] as MessageKey;
}