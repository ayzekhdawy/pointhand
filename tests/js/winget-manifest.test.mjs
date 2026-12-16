// SPDX-License-Identifier: Apache-2.0
import { test } from "node:test";
import assert from "node:assert/strict";
import { wingetManifests, PACKAGE_ID } from "../../scripts/winget-manifest.mjs";

const sha = "ab".repeat(32);

test("writes version, installer and locale manifests for a per-user NSIS installer", () => {
  const m = wingetManifests({ version: "0.3.0", tag: "v0.3.0", file: "out/PointHand-Setup-x64.exe", sha256: sha });
  assert.deepEqual(Object.keys(m).sort(), [PACKAGE_ID + ".installer.yaml", PACKAGE_ID + ".locale.en-US.yaml", PACKAGE_ID + ".yaml"]);
  const inst = m[PACKAGE_ID + ".installer.yaml"];
  assert.match(inst, /InstallerType: nullsoft/);
  assert.match(inst, /Scope: user/);
  assert.match(inst, /InstallerUrl: https:\/\/github.com\/ayzekhdawy\/pointhand\/releases\/download\/v0.3.0\/PointHand-Setup-x64.exe/);
  assert.match(inst, new RegExp("InstallerSha256: " + sha.toUpperCase()));
  assert.match(inst, /ManifestType: installer/);
  assert.match(m[PACKAGE_ID + ".yaml"], /PackageVersion: "0.3.0"/);
  assert.match(m[PACKAGE_ID + ".locale.en-US.yaml"], /License: Apache-2.0/);
  for (const text of Object.values(m)) assert.match(text, /^# yaml-language-server: \$schema=https:\/\/aka.ms\/winget-manifest\./);
});

test("refuses a bad version or hash", () => {
  assert.throws(() => wingetManifests({ version: "v1", tag: "v1", file: "a.exe", sha256: sha }));
  assert.throws(() => wingetManifests({ version: "1.0.0", tag: "v1.0.0", file: "a.exe", sha256: "nope" }));
});
