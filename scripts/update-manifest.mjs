// SPDX-License-Identifier: Apache-2.0
// Writes latest.json, the signed update manifest the Tauri updater reads.
// Usage: node scripts/update-manifest.mjs <version> <tag> <installer> <installer.sig> <out.json>
import { readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

export function updateManifest({ version, tag, file, signature, notes = "", date = new Date() }) {
  if (!/^\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$/.test(version)) throw new Error("version must look like 1.2.3");
  if (!signature.trim()) throw new Error("the update signature is empty");
  return {
    version,
    notes,
    pub_date: date.toISOString(),
    platforms: {
      "windows-x86_64": {
        signature: signature.trim(),
        url: "https://github.com/ayzekhdawy/pointhand/releases/download/" + encodeURIComponent(tag) + "/" + encodeURIComponent(basename(file)),
      },
    },
  };
}

if (process.argv[1]?.endsWith("update-manifest.mjs") && process.argv.length >= 7) {
  const [version, tag, file, sigFile, out] = process.argv.slice(2);
  const m = updateManifest({ version, tag, file, signature: readFileSync(sigFile, "utf8"), notes: "See the release notes on GitHub." });
  writeFileSync(out, JSON.stringify(m, null, 2) + "\n");
  console.log("latest.json for " + version + " -> " + m.platforms["windows-x86_64"].url);
}
