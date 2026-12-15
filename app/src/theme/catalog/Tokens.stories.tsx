// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import type { Story } from '@ladle/react';
import {
  brandRamp,
  durations,
  easing,
  elevation,
  radii,
  spacing,
  typeRamp,
} from '../tokens';
import { ThemeColumns } from './ThemeColumns';

export default { title: 'Design system' };

const COLOR_VARS = [
  'surface-base',
  'surface-elevated',
  'surface-sunken',
  'text',
  'text-secondary',
  'accent',
  'accent-strong',
  'accent-text',
  'success',
  'warning',
  'danger',
  'info',
  'thinking',
];

const Swatch = ({ name }: { name: string }) => (
  <div
    style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 4 }}
  >
    <span
      style={{
        width: 28,
        height: 20,
        borderRadius: 4,
        background: 'var(--ph-color-' + name + ')',
        border: '1px solid rgb(var(--ph-rgb-fg) / 0.2)',
      }}
    />
    <code style={{ font: '12px/16px var(--ph-font-mono)' }}>
      --ph-color-{name}
    </code>
  </div>
);

export const Tokens: Story = () => (
  <ThemeColumns>
    <h3
      style={{
        font: '600 20px/28px var(--ph-font-display)',
        margin: '0 0 8px',
      }}
    >
      Colour
    </h3>
    {COLOR_VARS.map((n) => (
      <Swatch key={n} name={n} />
    ))}
    <h3
      style={{
        font: '600 20px/28px var(--ph-font-display)',
        margin: '16px 0 8px',
      }}
    >
      Type ramp
    </h3>
    {Object.entries(typeRamp).map(([name, t]) => (
      <div
        key={name}
        style={{
          font:
            t.weight + ' ' + t.size + 'px/' + t.lineHeight + 'px ' + t.family,
        }}
      >
        {name} {t.size}/{t.lineHeight} — Merhaba İstanbul, ışık
      </div>
    ))}
    <h3
      style={{
        font: '600 20px/28px var(--ph-font-display)',
        margin: '16px 0 8px',
      }}
    >
      Elevation and radii
    </h3>
    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 12 }}>
      {Object.keys(elevation.dark).map((level) => (
        <div
          key={level}
          style={{
            width: 56,
            height: 40,
            borderRadius: radii.medium,
            background: 'var(--ph-color-surface-elevated)',
            boxShadow: 'var(--ph-shadow-' + level + ')',
            display: 'grid',
            placeItems: 'center',
            font: '12px var(--ph-font-text)',
          }}
        >
          {level}
        </div>
      ))}
    </div>
  </ThemeColumns>
);

export const BrandRamp: Story = () => (
  <div style={{ display: 'flex' }}>
    {Object.entries(brandRamp).map(([step, hex]) => (
      <div
        key={step}
        style={{
          width: 56,
          height: 56,
          background: hex,
          color: Number(step) > 100 ? '#000' : '#fff',
          font: '11px sans-serif',
          padding: 4,
        }}
      >
        {step}
        <br />
        {hex}
      </div>
    ))}
  </div>
);

export const SpacingAndMotion: Story = () => (
  <ThemeColumns>
    {Object.entries(spacing).map(([name, px]) => (
      <div
        key={name}
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 8,
          font: '12px var(--ph-font-text)',
        }}
      >
        <span
          style={{ width: px, height: 8, background: 'var(--ph-color-accent)' }}
        />
        {name} = {px}px
      </div>
    ))}
    <div style={{ marginTop: 12, font: '12px var(--ph-font-text)' }}>
      {Object.entries(durations).map(([n, ms]) => (
        <div key={n}>
          {n}: {ms} ms
        </div>
      ))}
      {Object.entries(easing).map(([n, c]) => (
        <div key={n}>
          {n}: {c}
        </div>
      ))}
    </div>
  </ThemeColumns>
);
