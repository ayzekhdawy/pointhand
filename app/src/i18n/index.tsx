// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * UI strings in English and Turkish. The language follows Windows (the
 * WebView2 locale) unless the user picks one in Settings; the choice is
 * shared by every PointHand window through localStorage.
 */

import {
  createContext,
  type ReactNode,
  use,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from 'react';
import { en, type MessageKey } from './en';
import { tr } from './tr';

export type Locale = 'en' | 'tr';
export type LocalePreference = 'system' | Locale;
export type { MessageKey };

export const LOCALE_KEY = 'pointhand.locale';
export const catalogs: Record<Locale, Record<MessageKey, string>> = { en, tr };
export const LOCALE_NAMES: Record<Locale, string> = {
  en: 'English',
  tr: 'Türkçe',
};

export function systemLocale(): Locale {
  const langs = navigator.languages ?? [navigator.language];
  return langs.some((l) => l?.toLowerCase().startsWith('tr')) ? 'tr' : 'en';
}

export function readLocalePreference(): LocalePreference {
  try {
    const v = localStorage.getItem(LOCALE_KEY);
    return v === 'en' || v === 'tr' ? v : 'system';
  } catch {
    return 'system';
  }
}

export function writeLocalePreference(pref: LocalePreference): void {
  try {
    if (pref === 'system') localStorage.removeItem(LOCALE_KEY);
    else localStorage.setItem(LOCALE_KEY, pref);
  } catch {
    // Storage unavailable: lasts for this session only.
  }
}

export function resolveLocale(pref: LocalePreference): Locale {
  return pref === 'system' ? systemLocale() : pref;
}

/** Fills {name} placeholders. */
export function format(
  template: string,
  vars?: Record<string, string | number>,
): string {
  if (!vars) return template;
  return template.replace(/\{(\w+)\}/g, (m, k: string) =>
    k in vars ? String(vars[k]) : m,
  );
}

export function translate(
  locale: Locale,
  key: MessageKey,
  vars?: Record<string, string | number>,
): string {
  return format(catalogs[locale][key] ?? en[key], vars);
}

/** Locale-correct upper case (Turkish i → İ, ı → I). */
export function upper(text: string, locale: Locale): string {
  return text.toLocaleUpperCase(locale === 'tr' ? 'tr-TR' : 'en-US');
}

export interface I18nState {
  locale: Locale;
  preference: LocalePreference;
  setPreference: (pref: LocalePreference) => void;
  t: (key: MessageKey, vars?: Record<string, string | number>) => string;
}

const I18nContext = createContext<I18nState | null>(null);

export function I18nProvider({ children }: { children: ReactNode }) {
  const [preference, setPreference] =
    useState<LocalePreference>(readLocalePreference);
  const locale = resolveLocale(preference);

  const choose = useCallback((pref: LocalePreference) => {
    writeLocalePreference(pref);
    setPreference(pref);
  }, []);

  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === null || e.key === LOCALE_KEY)
        setPreference(readLocalePreference());
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  const value = useMemo<I18nState>(
    () => ({
      locale,
      preference,
      setPreference: choose,
      t: (key, vars) => translate(locale, key, vars),
    }),
    [locale, preference, choose],
  );
  return <I18nContext value={value}>{children}</I18nContext>;
}

/** Strings for the current language. Outside a provider it follows Windows. */
export function useI18n(): I18nState {
  const ctx = use(I18nContext);
  if (ctx) return ctx;
  const preference = readLocalePreference();
  const locale = resolveLocale(preference);
  return {
    locale,
    preference,
    setPreference: writeLocalePreference,
    t: (key, vars) => translate(locale, key, vars),
  };
}
