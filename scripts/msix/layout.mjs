// SPDX-License-Identifier: Apache-2.0
// Lays out the MSIX package folder from a Store-flavour build:
//   PointHand.exe, voice/ (sidecar), mcp/ (pointhand-mcp.exe), Assets/, AppxManifest.xml
// Usage: node scripts/msix/layout.mjs <out-dir> [--no-unvirtualized]
import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { execFileSync } from "node:child_process";

const root = resolve(import.meta.dirname, "..", "..");
export const ASSETS = ["StoreLogo.png", "Square44x44Logo.png", "Square71x71Logo.png", "Square150x150Logo.png", "Square310x310Logo.png"];

export function findExe(release) {
  for (const name of ["PointHand.exe", "pointhand-app.exe", "pointhand.exe"]) {
    const p = join(release, name);
    if (existsSync(p)) return p;
  }
  throw new Error("No Store build found in " + release + "; run the store build first.");
}

if (process.argv[1]?.endsWith("layout.mjs") && process.argv[2]) {
  const out = resolve(process.argv[2]);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(join(out, "Assets"), { recursive: true });
  cpSync(findExe(join(root, "app", "src-tauri", "target", "release")), join(out, "PointHand.exe"));
  // Same resources as tauri.voice.conf.json.
  cpSync(join(root, "voice-bundle"), join(out, "voice"), { recursive: true });
  cpSync(join(root, "mcp-bundle"), join(out, "mcp"), { recursive: true });
  for (const a of ASSETS) cpSync(join(root, "app", "src-tauri", "icons", a), join(out, "Assets", a));
  const args = [join(root, "scripts", "msix", "manifest.mjs"), join(out, "AppxManifest.xml")];
  if (process.argv.includes("--no-unvirtualized")) args.push("--no-unvirtualized");
  execFileSync(process.execPath, args, { stdio: "inherit" });
  console.log("MSIX layout ready: " + out);
}
