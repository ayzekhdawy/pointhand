#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
// Renders every PNG/ICO from the SVG sources in assets/brand with the Tauri
// CLI's icon command (no extra dependencies). Run from the repo root:
//   node scripts/brand/build-icons.mjs
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..', '..');
const brand = join(root, 'assets', 'brand');
const app = join(root, 'app');
const icons = join(app, 'src-tauri', 'icons');

function tauriIcon(svg, out, sizes) {
  const args = ['tauri', 'icon', svg, '-o', out];
  if (sizes) args.push('-p', sizes.join(','));
  execFileSync('bunx', args, { cwd: app, stdio: 'inherit' });
}

function pngs(svg, sizes) {
  const dir = mkdtempSync(join(tmpdir(), 'ph-icons-'));
  tauriIcon(svg, dir, sizes);
  return { file: (size) => join(dir, size + 'x' + size + '.png'), done: () => rmSync(dir, { recursive: true, force: true }) };
}

// 1. App, installer and Store icons.
tauriIcon(join(brand, 'pointhand-icon.svg'), icons);

// 2. Light, dark and high-contrast PNGs.
const sizes = [16, 24, 32, 48, 64, 128, 256, 512];
mkdirSync(join(brand, 'png'), { recursive: true });
for (const variant of ['icon', 'icon-light', 'icon-dark', 'icon-high-contrast']) {
  const r = pngs(join(brand, 'pointhand-' + variant + '.svg'), sizes);
  for (const s of sizes) copyFileSync(r.file(s), join(brand, 'png', 'pointhand-' + variant + '-' + s + '.png'));
  if (variant === 'icon') {
    copyFileSync(r.file(512), join(root, 'assets', 'logo.png'));
    copyFileSync(r.file(256), join(app, 'public', 'pointhand-logo.png'));
  }
  if (variant === 'icon-high-contrast') copyFileSync(r.file(512), join(root, 'assets', 'logo-black.png'));
  r.done();
}

// 3. Monochrome tray glyphs (16/24/32/48; the app loads the 32 px one).
mkdirSync(join(icons, 'tray'), { recursive: true });
for (const tone of ['white', 'black']) {
  const traySizes = [16, 24, 32, 48];
  const r = pngs(join(brand, 'tray-' + tone + '.svg'), traySizes);
  for (const s of traySizes) copyFileSync(r.file(s), join(icons, 'tray', 'tray-' + tone + '-' + s + '.png'));
  r.done();
}
console.log('Icons written.');
