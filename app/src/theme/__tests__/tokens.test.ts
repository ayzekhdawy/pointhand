// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  contrast,
  luminance,
  mix,
  parseHex,
  rgbChannels,
  toHex,
} from '../color';
import { cssVariables, paletteFor } from '../cssVariables';
import { generateThemeCss } from '../generateThemeCss';
import { pointhandThemes } from '../themes';
import {
  brand,
  brandRamp,
  durations,
  generateBrandRamp,
  radii,
  spacing,
  typeRamp,
} from '../tokens';

describe('colour helpers', () => {
  it('parses and prints hex', () => {
    expect(parseHex('#fff')).toEqual({ r: 255, g: 255, b: 255 });
    expect(toHex(parseHex('#3b2be0'))).toBe('#3B2BE0');
    expect(() => parseHex('red')).toThrow('Not a hex colour');
    expect(toHex({ r: 300, g: -4, b: 12.6 })).toBe('#FF000D');
  });
  it('mixes in linear light and measures contrast', () => {
    expect(mix('#000000', '#FFFFFF', 0)).toBe('#000000');
    expect(mix('#000000', '#FFFFFF', 1)).toBe('#FFFFFF');
    expect(luminance(mix('#000000', '#FFFFFF', 0.5))).toBeCloseTo(0.5, 2);
    expect(contrast('#000000', '#FFFFFF')).toBeCloseTo(21, 5);
    expect(contrast('#FFFFFF', '#000000')).toBeCloseTo(21, 5);
    expect(rgbChannels('#3B2BE0')).toBe('59 43 224');
  });
});

describe('brand ramp', () => {
  it('has 16 steps around the indigo base, dark to light', () => {
    const steps = Object.keys(brandRamp).map(Number);
    expect(steps).toEqual([
      10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160,
    ]);
    expect(brandRamp[80]).toBe(brand.indigo);
    const lum = steps.map((s) =>
      luminance(brandRamp[s as keyof typeof brandRamp]),
    );
    for (let i = 1; i < lum.length; i++)
      expect(lum[i]).toBeGreaterThan(lum[i - 1]);
  });
  it('works for any base colour', () => {
    expect(generateBrandRamp('#19D3F0')[80]).toBe('#19D3F0');
  });
});

describe('scales', () => {
  it('follow the 4 px grid, Windows radii, type ramp and motion timings', () => {
    for (const v of Object.values(spacing)) expect(v % 4).toBe(0);
    expect([radii.small, radii.medium, radii.large, radii.window]).toEqual([
      4, 8, 12, 8,
    ]);
    expect(Object.values(typeRamp).map((t) => t.size)).toEqual([
      12, 14, 14, 20, 28,
    ]);
    expect(typeRamp.title.family).toContain('Display');
    expect(typeRamp.body.family).toContain('Variable Text');
    expect(Object.values(durations)).toEqual([83, 167, 250, 333]);
  });
});

describe('theme palettes meet WCAG AA', () => {
  for (const mode of ['light', 'dark'] as const) {
    const p = paletteFor(mode);
    it(mode + ': text, secondary text, accent text and on-accent', () => {
      for (const surface of [p.surfaceBase, p.surfaceElevated]) {
        expect(contrast(p.text, surface)).toBeGreaterThanOrEqual(7);
        expect(contrast(p.textSecondary, surface)).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.accentText, surface)).toBeGreaterThanOrEqual(4.5);
        for (const s of [p.success, p.warning, p.danger, p.info]) {
          expect(contrast(s, surface)).toBeGreaterThanOrEqual(4.5);
        }
      }
      expect(contrast(p.onAccent, p.accent)).toBeGreaterThanOrEqual(4.5);
      expect(contrast(p.onAccent, p.accentStrong)).toBeGreaterThanOrEqual(4.5);
    });
  }
  it('high contrast reaches AAA (7:1) everywhere', () => {
    const p = paletteFor('highContrast');
    for (const fg of [
      p.text,
      p.textSecondary,
      p.accentText,
      p.success,
      p.warning,
      p.danger,
      p.info,
    ]) {
      expect(contrast(fg, p.surfaceBase)).toBeGreaterThanOrEqual(7);
    }
    expect(contrast(p.onAccent, p.accent)).toBeGreaterThanOrEqual(7);
  });
});

describe('CSS variables and Fluent themes', () => {
  it('exposes the same variable names in every mode', () => {
    const names = (m: 'light' | 'dark' | 'highContrast') =>
      Object.keys(cssVariables(m)).sort();
    expect(names('light')).toEqual(names('dark'));
    expect(names('highContrast')).toEqual(names('dark'));
    expect(cssVariables('light')['--ph-color-accent']).toBe(brand.indigo);
    expect(cssVariables('dark')['--ph-shadow-8']).toContain('rgba');
  });
  it('theme.css is up to date with the tokens (run bun run theme:css)', () => {
    // Windows checkouts may turn LF into CRLF; compare the content, not the line endings.
    const file = readFileSync(
      resolve(__dirname, '../theme.css'),
      'utf8',
    ).replace(/\r\n/g, '\n');
    expect(file).toBe(generateThemeCss());
  });
  it('Fluent themes use PointHand type, radii and motion', () => {
    for (const t of Object.values(pointhandThemes)) {
      expect(t.fontFamilyBase).toContain('Segoe UI Variable');
      expect(t.borderRadiusMedium).toBe('4px');
      expect(t.borderRadiusXLarge).toBe('12px');
      expect(t.durationNormal).toBe('167ms');
    }
    expect(pointhandThemes.light.colorBrandBackground).toBe(brand.indigo);
    expect(pointhandThemes.dark.colorBrandForeground1).toBe(brandRamp[120]);
  });
});
