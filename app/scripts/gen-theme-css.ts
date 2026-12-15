// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { writeFileSync } from 'node:fs';
import { generateThemeCss } from '../src/theme/generateThemeCss';

writeFileSync(
  new URL('../src/theme/theme.css', import.meta.url),
  generateThemeCss(),
);
console.log('src/theme/theme.css updated');
