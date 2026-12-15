// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Keeps UI colours on design tokens.
 *
 * Fails when app source (outside src/theme and tests) uses a raw hex or rgb()
 * colour, or a Tailwind palette class such as bg-amber-500. A file that must
 * keep a few (for example while it is being migrated) can be listed in
 * BASELINE with a count that may go down but never up.
 */
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';

const ROOT = new URL('..', import.meta.url).pathname.replace(
  /^\/([A-Za-z]:)/,
  '$1',
);
const SRC = join(ROOT, 'src');

const PALETTE =
  /\b(?:bg|text|border|ring|from|to|via|fill|stroke|shadow|outline|divide|placeholder|caret|accent|decoration)-(?:red|amber|yellow|neutral|gray|zinc|slate|stone|green|emerald|blue|sky|indigo|violet|purple|pink|rose|orange|lime|teal|cyan|fuchsia)-\d{2,3}\b/g;
const HEX = /(?<![\w&])#[0-9a-fA-F]{6}\b|(?<![\w&])#[0-9a-fA-F]{3}\b(?![\w-])/g;
const RGB = /\brgba?\(\s*\d/g;

/** Allowed palette-class counts per file. Empty: every file uses tokens. */
export const BASELINE = {};

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) {
      if (name === '__tests__' || name === 'theme' || name === 'testUtils')
        continue;
      yield* walk(p);
    } else if (
      /\.(tsx|ts)$/.test(name) &&
      !/\.(test|stories)\.tsx?$/.test(name)
    ) {
      yield p;
    }
  }
}

export function scan(file, text) {
  const problems = [];
  const palette = text.match(PALETTE) ?? [];
  const allowed = BASELINE[file] ?? 0;
  if (palette.length > allowed) {
    problems.push(
      file +
        ': ' +
        palette.length +
        ' Tailwind palette colour classes (allowed ' +
        allowed +
        '): ' +
        [...new Set(palette)].join(', ') +
        '. Use the --ph-color-* tokens.',
    );
  }
  for (const re of [HEX, RGB]) {
    for (const m of text.matchAll(re)) {
      const line = text.slice(0, m.index).split('\n').length;
      problems.push(
        file +
          ':' +
          line +
          ': raw colour "' +
          m[0] +
          '". Use a --ph-color-* or --ph-rgb-* token.',
      );
    }
  }
  return problems;
}

const problems = [];
for (const p of walk(SRC)) {
  const file = relative(ROOT, p).split(sep).join('/');
  problems.push(...scan(file, readFileSync(p, 'utf8')));
}
if (problems.length) {
  console.error(problems.join('\n'));
  console.error('\nUI token check failed (' + problems.length + ').');
  process.exit(1);
}
console.log('UI token check passed.');
