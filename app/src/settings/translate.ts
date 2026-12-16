// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Translation for plain helper functions that run outside a component.
 * Components use `useI18n().t`; helpers take a `t` and fall back to the
 * current language.
 */

import {
  type MessageKey,
  readLocalePreference,
  resolveLocale,
  translate,
} from '../i18n';

export type Translate = (
  key: MessageKey,
  vars?: Record<string, string | number>,
) => string;

export const currentT: Translate = (key, vars) =>
  translate(resolveLocale(readLocalePreference()), key, vars);
