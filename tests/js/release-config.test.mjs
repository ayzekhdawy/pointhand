// SPDX-License-Identifier: Apache-2.0
import { test } from "node:test";
import assert from "node:assert/strict";
import { releaseConfig, UPDATE_URL } from "../../scripts/release-config.mjs";

test("no secrets: unsigned, no updater, SmartScreen explained", () => {
  const { config, notes, signed } = releaseConfig({});
  assert.equal(config.plugins, undefined);
  assert.equal(config.bundle.createUpdaterArtifacts, undefined);
  assert.deepEqual(config.bundle.windows, {});
  assert.equal(signed, false);
  assert.ok(notes.some((n) => n.includes("SmartScreen")));
});

test("updater needs both the public key and the private key, and never writes the private key", () => {
  assert.equal(releaseConfig({ TAURI_UPDATER_PUBKEY: "pub" }).config.plugins, undefined);
  const env = { TAURI_UPDATER_PUBKEY: " pub ", TAURI_SIGNING_PRIVATE_KEY: "PRIVATE-SECRET", TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "PW-SECRET" };
  const { config } = releaseConfig(env);
  assert.equal(config.plugins.updater.pubkey, "pub");
  assert.deepEqual(config.plugins.updater.endpoints, [UPDATE_URL]);
  assert.equal(config.bundle.createUpdaterArtifacts, true);
  const text = JSON.stringify(config);
  assert.ok(!text.includes("PRIVATE-SECRET") && !text.includes("PW-SECRET"));
});

test("certificate signing uses the thumbprint only", () => {
  const thumb = "a".repeat(40);
  const { config, signed } = releaseConfig({ WINDOWS_CERT_THUMBPRINT: thumb, WINDOWS_CERTIFICATE: "BASE64PFX", WINDOWS_CERTIFICATE_PASSWORD: "PW" });
  assert.equal(config.bundle.windows.certificateThumbprint, "A".repeat(40));
  assert.equal(config.bundle.windows.digestAlgorithm, "sha256");
  assert.equal(signed, true);
  assert.ok(!JSON.stringify(config).includes("BASE64PFX"));
  assert.equal(releaseConfig({ WINDOWS_CERT_THUMBPRINT: "nope" }).signed, false);
});

test("Azure Trusted Signing wins when configured", () => {
  const { config } = releaseConfig({
    AZURE_TRUSTED_SIGNING_ENDPOINT: "https://weu.codesigning.azure.net",
    AZURE_TRUSTED_SIGNING_ACCOUNT: "acct",
    AZURE_TRUSTED_SIGNING_PROFILE: "prof",
    WINDOWS_CERT_THUMBPRINT: "b".repeat(40),
  });
  assert.equal(config.bundle.windows.signCommand.cmd, "trusted-signing-cli");
  assert.equal(config.bundle.windows.certificateThumbprint, undefined);
  assert.equal(config.bundle.windows.signCommand.args.at(-1), "%1");
});
