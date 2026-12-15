// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { I18nProvider } from '../../../i18n';
import { PointHandThemeProvider } from '../../../theme';
import { AppearanceSetting } from '../AppearanceSetting';

afterEach(() => localStorage.clear());

describe('AppearanceSetting language', () => {
  it('switches the UI to Turkish and back to following Windows', () => {
    render(
      <PointHandThemeProvider>
        <I18nProvider>
          <AppearanceSetting />
        </I18nProvider>
      </PointHandThemeProvider>,
    );
    const lang = screen.getByRole('radiogroup', { name: 'Language' });
    fireEvent.click(within(lang).getByLabelText('Türkçe'));
    expect(localStorage.getItem('pointhand.locale')).toBe('tr');
    const dil = screen.getByRole('radiogroup', { name: 'Dil' });
    expect(document.documentElement.lang).toBe('tr');
    fireEvent.click(within(dil).getAllByRole('radio')[0]);
    expect(localStorage.getItem('pointhand.locale')).toBeNull();
  });
});
