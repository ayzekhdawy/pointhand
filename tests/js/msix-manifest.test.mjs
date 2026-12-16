// SPDX-License-Identifier: Apache-2.0
import { test } from "node:test";
import assert from "node:assert/strict";
import { msixManifest, msixVersion, PLACEHOLDER } from "../../scripts/msix/manifest.mjs";

test("Store versions have four parts ending in 0", () => {
  assert.equal(msixVersion("0.2.0"), "0.2.0.0");
  assert.equal(msixVersion("1.4.2-beta.1"), "1.4.2.0");
  assert.throws(() => msixVersion("v1"));
});

test("declares the capabilities, aliases and startup task the Store flavour needs", () => {
  const xml = msixManifest({ version: "0.3.0" });
  for (const needle of [
    'Name="runFullTrust"',
    'Name="graphicsCaptureProgrammatic"',
    'Name="graphicsCaptureWithoutBorder"',
    'DeviceCapability Name="microphone"',
    'Capability Name="internetClient"',
    'Alias="pointhand.exe"',
    'Alias="pointhand-mcp.exe"',
    'Executable="mcp\\pointhand-mcp.exe"',
    'TaskId="PointHandStartup" Enabled="false"',
    'uap10:TrustLevel="mediumIL"',
    'uap10:RuntimeBehavior="packagedClassicApp"',
    "$(KnownFolder:RoamingAppData)\\Claude",
  ]) assert.ok(xml.includes(needle), needle);
  assert.ok(!xml.includes("uiAccess"), "never asks for uiAccess");
  assert.ok(xml.includes('Name="' + PLACEHOLDER.name + '"'));
});

test("the fallback package has no unvirtualizedResources", () => {
  const xml = msixManifest({ version: "0.3.0", unvirtualized: false });
  assert.ok(!xml.includes("unvirtualizedResources"));
  assert.ok(!xml.includes("ExcludedDirectories"));
});

test("uses the Partner Center identity and escapes it", () => {
  const xml = msixManifest({ version: "0.3.0", name: "12345Ayzek.PointHand", publisher: "CN=ABCD-1234", publisherDisplayName: "A & B" });
  assert.ok(xml.includes('Name="12345Ayzek.PointHand" Publisher="CN=ABCD-1234" Version="0.3.0.0"'));
  assert.ok(xml.includes("A &amp; B"));
  assert.throws(() => msixManifest({ version: "0.3.0", publisher: "Ayzek" }));
});
