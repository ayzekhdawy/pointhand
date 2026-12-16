// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { describe, it, expect } from 'vitest';
import { stripAnsi, toSegments } from '../ansi';

const E = String.fromCharCode(27);

describe('ansi', () => {
  it('keeps plain text', () => {
    expect(toSegments('hello\nworld')).toEqual([{ text: 'hello\nworld' }]);
  });

  it('reads colours, bold and reset', () => {
    const s = toSegments(E + '[31merror' + E + '[0m ok ' + E + '[1;92mgood' + E + '[22m!');
    expect(s).toEqual([
      { text: 'error', fg: 'red' },
      { text: ' ok ' },
      { text: 'good', fg: 'bright-green', bold: true },
      { text: '!', fg: 'bright-green' },
    ]);
  });

  it('drops cursor moves, titles and bells', () => {
    expect(stripAnsi(E + ']0;title' + String.fromCharCode(7) + 'a' + E + '[2Kb' + E + '[?25lc' + String.fromCharCode(7))).toBe('abc');
  });

  it('redraws a line after a carriage return', () => {
    expect(stripAnsi('10%\r50%\r100%\ndone\r\n')).toBe('100%\ndone\n');
  });

  it('merges neighbours with the same style', () => {
    expect(toSegments('a' + E + '[0mb')).toEqual([{ text: 'ab' }]);
  });
});
