// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { act, render, renderHook, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  catalogs,
  format,
  I18nProvider,
  LOCALE_KEY,
  readLocalePreference,
  resolveLocale,
  systemLocale,
  translate,
  upper,
  useI18n,
  writeLocalePreference,
  type MessageKey,
} from '..';
import { en } from '../en';

const placeholders = (s: string) =>
  [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

describe('catalogues', () => {
  it('Turkish has every English key, no extras, and no empty strings', () => {
    const enKeys = Object.keys(en).sort();
    expect(Object.keys(catalogs.tr).sort()).toEqual(enKeys);
    for (const loc of ['en', 'tr'] as const) {
      for (const k of enKeys)
        expect(catalogs[loc][k as MessageKey].trim()).not.toBe('');
    }
  });

  it('keeps the same placeholders in every language', () => {
    for (const k of Object.keys(en) as MessageKey[]) {
      expect(placeholders(catalogs.tr[k])).toEqual(placeholders(en[k]));
    }
  });
});

describe('helpers', () => {
  it('formats placeholders and leaves unknown ones', () => {
    expect(format('Hi {name}, {n} left {x}', { name: 'Ada', n: 2 })).toBe(
      'Hi Ada, 2 left {x}',
    );
    expect(format('plain')).toBe('plain');
  });

  it('falls back to English for a missing key', () => {
    const tr = catalogs.tr as Record<string, string>;
    const saved = tr['agent.stop'];
    delete tr['agent.stop'];
    expect(translate('tr', 'agent.stop')).toBe(en['agent.stop']);
    tr['agent.stop'] = saved;
  });

  it('upper-cases with Turkish rules', () => {
    expect(upper('istanbul', 'tr')).toBe('İSTANBUL');
    expect(upper('istanbul', 'en')).toBe('ISTANBUL');
  });

  it('reads the Windows language', () => {
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['tr-TR', 'en-US']);
    expect(systemLocale()).toBe('tr');
    expect(resolveLocale('system')).toBe('tr');
    expect(resolveLocale('en')).toBe('en');
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(undefined as never);
    vi.spyOn(navigator, 'language', 'get').mockReturnValue('en-GB');
    expect(systemLocale()).toBe('en');
  });

  it('stores and clears the preference, surviving broken storage', () => {
    writeLocalePreference('tr');
    expect(localStorage.getItem(LOCALE_KEY)).toBe('tr');
    expect(readLocalePreference()).toBe('tr');
    writeLocalePreference('system');
    expect(localStorage.getItem(LOCALE_KEY)).toBeNull();
    localStorage.setItem(LOCALE_KEY, 'xx');
    expect(readLocalePreference()).toBe('system');
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('denied');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('denied');
    });
    expect(readLocalePreference()).toBe('system');
    expect(() => writeLocalePreference('en')).not.toThrow();
  });
});

function Probe() {
  const { t, locale, setPreference } = useI18n();
  return (
    <button onClick={() => setPreference(locale === 'en' ? 'tr' : 'en')}>
      {t('agent.stop')}
    </button>
  );
}

describe('I18nProvider', () => {
  it('switches language, sets the document lang and follows other windows', () => {
    render(
      <I18nProvider>
        <Probe />
      </I18nProvider>,
    );
    expect(screen.getByRole('button').textContent).toBe(en['agent.stop']);
    act(() => screen.getByRole('button').click());
    expect(screen.getByRole('button').textContent).toBe(
      catalogs.tr['agent.stop'],
    );
    expect(document.documentElement.lang).toBe('tr');
    expect(localStorage.getItem(LOCALE_KEY)).toBe('tr');

    localStorage.setItem(LOCALE_KEY, 'en');
    act(() => {
      window.dispatchEvent(new StorageEvent('storage', { key: 'other' }));
    });
    expect(screen.getByRole('button').textContent).toBe(
      catalogs.tr['agent.stop'],
    );
    act(() => {
      window.dispatchEvent(new StorageEvent('storage', { key: LOCALE_KEY }));
    });
    expect(screen.getByRole('button').textContent).toBe(en['agent.stop']);
  });

  it('works outside a provider', () => {
    localStorage.setItem(LOCALE_KEY, 'tr');
    const { result } = renderHook(() => useI18n());
    expect(result.current.locale).toBe('tr');
    expect(result.current.t('agent.stop')).toBe(catalogs.tr['agent.stop']);
    result.current.setPreference('en');
    expect(localStorage.getItem(LOCALE_KEY)).toBe('en');
  });
});
