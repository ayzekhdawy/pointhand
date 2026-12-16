// SPDX-License-Identifier: Apache-2.0
// Writes the three winget manifests (version, installer, defaultLocale) for a
// release, ready to submit to microsoft/winget-pkgs.
// Usage: node scripts/winget-manifest.mjs <version> <tag> <installer.exe> <out-dir>
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

export const PACKAGE_ID = "ayzekhdawy.PointHand";
const SCHEMA = "1.10.0";
const REPO = "https://github.com/ayzekhdawy/pointhand";

function yaml(kind, fields) {
  const head = "# yaml-language-server: $schema=https://aka.ms/winget-manifest." + kind + "." + SCHEMA + ".schema.json\n";
  return head + "\n" + Object.entries(fields).map(([k, v]) => k + ":" + (String(v).startsWith("\n") ? "" : " ") + v).join("\n") + "\n";
}

function q(text) {
  return JSON.stringify(String(text));
}

export function wingetManifests({ version, tag, file, sha256 }) {
  // winget versions have no leading "v"; pre-release suffixes are allowed.
  if (!/^\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$/.test(version)) throw new Error("version must look like 1.2.3");
  if (!/^[0-9a-fA-F]{64}$/.test(sha256)) throw new Error("sha256 must be 64 hex characters");
  const url = REPO + "/releases/download/" + encodeURIComponent(tag) + "/" + encodeURIComponent(basename(file));
  const base = { PackageIdentifier: PACKAGE_ID, PackageVersion: q(version) };
  return {
    [PACKAGE_ID + ".yaml"]: yaml("version", { ...base, DefaultLocale: "en-US", ManifestType: "version", ManifestVersion: SCHEMA }),
    [PACKAGE_ID + ".installer.yaml"]: yaml("installer", {
      ...base,
      InstallerType: "nullsoft",
      Scope: "user",
      InstallModes: "\n  - interactive\n  - silent",
      UpgradeBehavior: "install",
      ReleaseDate: q(new Date().toISOString().slice(0, 10)),
      Installers: "\n  - Architecture: x64\n    InstallerUrl: " + url + "\n    InstallerSha256: " + sha256.toUpperCase(),
      ManifestType: "installer",
      ManifestVersion: SCHEMA,
    }),
    [PACKAGE_ID + ".locale.en-US.yaml"]: yaml("defaultLocale", {
      ...base,
      PackageLocale: "en-US",
      Publisher: "ayzekhdawy",
      PublisherUrl: "https://github.com/ayzekhdawy",
      PackageName: "PointHand",
      PackageUrl: REPO,
      License: "Apache-2.0",
      LicenseUrl: REPO + "/blob/main/LICENSE",
      ShortDescription: q("A desktop assistant for Windows that sees your screen, listens, and points and clicks for you."),
      Moniker: "pointhand",
      Tags: "\n  - assistant\n  - automation\n  - mcp\n  - voice",
      ReleaseNotesUrl: REPO + "/releases/tag/" + encodeURIComponent(tag),
      ManifestType: "defaultLocale",
      ManifestVersion: SCHEMA,
    }),
  };
}

if (process.argv[1]?.endsWith("winget-manifest.mjs") && process.argv.length >= 6) {
  const [version, tag, file, out] = process.argv.slice(2);
  const sha256 = createHash("sha256").update(readFileSync(file)).digest("hex");
  const files = wingetManifests({ version, tag, file, sha256 });
  const dir = join(out, "manifests", "a", "ayzekhdawy", "PointHand", version);
  mkdirSync(dir, { recursive: true });
  for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, name), text);
  console.log("winget manifests for " + version + " in " + dir);
}
