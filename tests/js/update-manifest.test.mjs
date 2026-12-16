// SPDX-License-Identifier: Apache-2.0
import { test } from "node:test";
import assert from "node:assert/strict";
import { updateManifest } from "../../scripts/update-manifest.mjs";

test("points the Windows entry at the release asset with its signature", () => {
  const m = updateManifest({ version: "0.3.0", tag: "v0.3.0", file: "out/PointHand-Setup-x64.exe", signature: " sig== \n", date: new Date("2026-12-16T10:00:00Z") });
  assert.equal(m.version, "0.3.0");
  assert.equal(m.pub_date, "2026-12-16T10:00:00.000Z");
  assert.equal(m.platforms["windows-x86_64"].signature, "sig==");
  assert.equal(m.platforms["windows-x86_64"].url, "https://github.com/ayzekhdawy/pointhand/releases/download/v0.3.0/PointHand-Setup-x64.exe");
});

test("refuses a bad version or an empty signature", () => {
  assert.throws(() => updateManifest({ version: "v1", tag: "v1", file: "a.exe", signature: "s" }));
  assert.throws(() => updateManifest({ version: "1.0.0", tag: "v1.0.0", file: "a.exe", signature: "  " }));
});
