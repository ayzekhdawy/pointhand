// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Small colour helpers used to derive the brand ramp and theme values.
 * Mixing happens in linear sRGB so tints and shades stay perceptually even.
 */

export interface Rgb {
  r: number;
  g: number;
  b: number;
}

/** Parses `#rgb` or `#rrggbb`. Throws on anything else. */
export function parseHex(hex: string): Rgb {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) throw new Error('Not a hex colour: ' + hex);
  let h = m[1];
  if (h.length === 3)
    h = h
      .split('')
      .map((c) => c + c)
      .join('');
  return {
    r: parseInt(h.slice(0, 2), 16),
    g: parseInt(h.slice(2, 4), 16),
    b: parseInt(h.slice(4, 6), 16),
  };
}

export function toHex({ r, g, b }: Rgb): string {
  const p = (n: number) =>
    Math.round(Math.min(255, Math.max(0, n)))
      .toString(16)
      .padStart(2, '0');
  return ('#' + p(r) + p(g) + p(b)).toUpperCase();
}

const toLinear = (c: number) => {
  const s = c / 255;
  return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
};
const fromLinear = (l: number) =>
  255 * (l <= 0.0031308 ? l * 12.92 : 1.055 * l ** (1 / 2.4) - 0.055);

/** Mixes `a` toward `b` by `t` (0 = a, 1 = b) in linear light. */
export function mix(a: string, b: string, t: number): string {
  const x = parseHex(a);
  const y = parseHex(b);
  const m = (p: number, q: number) =>
    fromLinear(toLinear(p) * (1 - t) + toLinear(q) * t);
  return toHex({ r: m(x.r, y.r), g: m(x.g, y.g), b: m(x.b, y.b) });
}

/** WCAG relative luminance (0 black … 1 white). */
export function luminance(hex: string): number {
  const { r, g, b } = parseHex(hex);
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

/** WCAG contrast ratio between two colours (1 … 21). */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (hi + 0.05) / (lo + 0.05);
}

/** `#3B2BE0` → `"59 43 224"`, for `rgb(var(--x) / alpha)` in CSS. */
export function rgbChannels(hex: string): string {
  const { r, g, b } = parseHex(hex);
  return r + ' ' + g + ' ' + b;
}
