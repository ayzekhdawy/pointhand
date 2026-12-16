// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { test } from "node:test";
import assert from "node:assert/strict";
import { stripSignature } from "../scripts/pe-signature.mjs";

function fakePe({ pe32plus = true, sig = 0 } = {}) {
  const peOff = 0x80;
  const opt = peOff + 24;
  const dirs = opt + (pe32plus ? 112 : 96);
  const body = dirs + 16 * 8 + 64;
  const buf = Buffer.alloc(body + sig);
  buf.writeUInt16LE(0x5a4d, 0);
  buf.writeUInt32LE(peOff, 0x3c);
  buf.writeUInt32LE(0x00004550, peOff);
  buf.writeUInt16LE(pe32plus ? 0x20b : 0x10b, opt);
  buf.writeUInt32LE(16, dirs - 4);
  if (sig) {
    buf.writeUInt32LE(body, dirs + 32);
    buf.writeUInt32LE(sig, dirs + 36);
    buf.fill(0xaa, body);
  }
  return { buf, body, entry: dirs + 32 };
}

test("removes a trailing signature and clears the directory entry", () => {
  for (const pe32plus of [true, false]) {
    const { buf, body, entry } = fakePe({ pe32plus, sig: 40 });
    const out = stripSignature(buf);
    assert.equal(out.length, body);
    assert.equal(out.readUInt32LE(entry), 0);
    assert.equal(out.readUInt32LE(entry + 4), 0);
    assert.equal(buf.readUInt32LE(entry + 4), 40, "input is not changed");
  }
});

test("leaves an unsigned file as it is", () => {
  const { buf } = fakePe();
  assert.equal(stripSignature(buf), buf);
});

test("refuses files that are not PE or have a misplaced signature", () => {
  assert.throws(() => stripSignature(Buffer.alloc(100)), /not a PE/);
  const { buf, entry } = fakePe({ sig: 40 });
  buf.writeUInt32LE(30, entry + 4);
  assert.throws(() => stripSignature(buf), /not at the end/);
});
