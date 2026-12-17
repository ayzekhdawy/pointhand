// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect } from 'vitest';
import { TIPS, TIPS_TR } from '../tips';

describe('Turkish tips', () => {
  it('has one Turkish tip for every English tip', () => {
    expect(TIPS_TR).toHaveLength(TIPS.length);
  });
});
