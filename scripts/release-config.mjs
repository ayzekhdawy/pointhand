// SPDX-License-Identifier: Apache-2.0
// Writes the release-only Tauri config overlay from public inputs in the
// environment: the updater public key and endpoint, and how to sign.
// Private keys, certificates and passwords are never written to the file;
// Tauri and signtool read them from the environment or the certificate store.
// Usage: node scripts/release-config.mjs <out.json>
import { writeFileSync } from "node:fs";

export const UPDATE_URL = "https://github.com/ayzekhdawy/pointhand/releases/latest/download/latest.json";
export const TIMESTAMP_URL = "http://timestamp.digicert.com";

/** The overlay for a given environment, and notes for the job summary. */
export function releaseConfig(env) {
  const notes = [];
  const windows = {};
  const config = { bundle: { windows } };
  const pubkey = (env.TAURI_UPDATER_PUBKEY || "").trim();
  if (pubkey && env.TAURI_SIGNING_PRIVATE_KEY) {
    config.bundle.createUpdaterArtifacts = true;
    config.plugins = { updater: { pubkey, endpoints: [env.PH_UPDATE_URL || UPDATE_URL], windows: { installMode: "passive" } } };
    notes.push("Updater: signed update manifest (latest.json) is built.");
  } else {
    notes.push("Updater: off (TAURI_UPDATER_PUBKEY and TAURI_SIGNING_PRIVATE_KEY secrets not set). This build will not update itself.");
  }
  const thumb = (env.WINDOWS_CERT_THUMBPRINT || "").trim();
  if (env.AZURE_TRUSTED_SIGNING_ENDPOINT && env.AZURE_TRUSTED_SIGNING_ACCOUNT && env.AZURE_TRUSTED_SIGNING_PROFILE) {
    windows.signCommand = {
      cmd: "trusted-signing-cli",
      args: ["-e", env.AZURE_TRUSTED_SIGNING_ENDPOINT, "-a", env.AZURE_TRUSTED_SIGNING_ACCOUNT, "-c", env.AZURE_TRUSTED_SIGNING_PROFILE, "-d", "PointHand", "%1"],
    };
    notes.push("Signing: Azure Trusted Signing.");
  } else if (/^[0-9A-Fa-f]{40}$/.test(thumb)) {
    windows.certificateThumbprint = thumb.toUpperCase();
    windows.digestAlgorithm = "sha256";
    windows.timestampUrl = env.WINDOWS_TIMESTAMP_URL || TIMESTAMP_URL;
    notes.push("Signing: code-signing certificate " + thumb.slice(0, 8) + "….");
  } else {
    notes.push("Signing: none. Windows SmartScreen will warn (\"Windows protected your PC\") until the installer is signed and has a reputation; users choose More info → Run anyway.");
  }
  return { config, notes, signed: notes.every((n) => !n.startsWith("Signing: none")) };
}

if (import.meta.url === new URL(process.argv[1], "file:").href || process.argv[1]?.endsWith("release-config.mjs")) {
  const out = process.argv[2];
  if (out) {
    const { config, notes } = releaseConfig(process.env);
    writeFileSync(out, JSON.stringify(config, null, 2) + "\n");
    for (const n of notes) console.log(n);
  }
}
