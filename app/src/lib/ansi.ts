// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Terminal text → styled segments for the terminal pane. Understands the
 * colour and bold codes (SGR) and drops every other control sequence
 * (cursor moves, titles). A lone carriage return redraws the line, as a
 * progress bar does.
 */

export interface Segment {
  text: string;
  fg?: string;
  bold?: boolean;
}

const COLOURS = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'];

const ESC = String.fromCharCode(27);
const BEL = String.fromCharCode(7);
const SEQ = new RegExp(ESC + '\\][^' + BEL + ESC + ']*(?:' + BEL + '|' + ESC + '\\\\)|' + ESC + '\\[([0-?]*)([ -/]*)([@-~])|' + ESC + '.', 'g');

/** Plain text without any escape sequences or redrawn parts. */
export function stripAnsi(raw: string): string {
  return toSegments(raw).map((s) => s.text).join('');
}

/** Keeps only what follows the last carriage return on each line. */
function redraw(text: string): string {
  return text
    .replace(/\r\n/g, '\n')
    .split('\n')
    .map((line) => {
      const parts = line.split('\r').filter((p) => p.length > 0);
      return parts.length ? parts[parts.length - 1] : '';
    })
    .join('\n');
}

export function toSegments(raw: string): Segment[] {
  const out: Segment[] = [];
  let fg: string | undefined;
  let bold = false;
  let last = 0;
  const push = (text: string) => {
    if (!text) return;
    const prev = out[out.length - 1];
    if (prev && prev.fg === fg && Boolean(prev.bold) === bold) prev.text += text;
    else out.push({ text, ...(fg ? { fg } : {}), ...(bold ? { bold } : {}) });
  };
  const source = redraw(raw);
  SEQ.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = SEQ.exec(source)) !== null) {
    push(source.slice(last, m.index));
    last = m.index + m[0].length;
    if (m[3] === 'm') {
      const codes = (m[1] || '0').split(';').map((c) => Number(c || '0'));
      for (const c of codes) {
        if (c === 0) {
          fg = undefined;
          bold = false;
        } else if (c === 1) bold = true;
        else if (c === 22) bold = false;
        else if (c === 39) fg = undefined;
        else if (c >= 30 && c <= 37) fg = COLOURS[c - 30];
        else if (c >= 90 && c <= 97) fg = 'bright-' + COLOURS[c - 90];
      }
    }
  }
  push(source.slice(last));
  // Remaining control characters (bell, backspace) are dropped.
  return out
    // eslint-disable-next-line no-control-regex
    .map((s) => ({ ...s, text: s.text.replace(/[\x00-\x08\x0b-\x1f\x7f]/g, '') }))
    .filter((s) => s.text.length > 0);
}

/** Segments with a stable key (their start offset in the plain text). */
export function keyedSegments(raw: string): (Segment & { key: number })[] {
  let at = 0;
  return toSegments(raw).map((s) => {
    const key = at;
    at += s.text.length;
    return { ...s, key };
  });
}
