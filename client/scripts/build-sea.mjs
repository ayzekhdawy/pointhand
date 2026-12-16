// SPDX-License-Identifier: Apache-2.0
// Builds pointhand-mcp(.exe): one native executable with Node and the MCP
// server inside (Node single executable application), so users need no Node.
// Usage: node scripts/build-sea.mjs [outDir]   (run "npm run build" first)
// The output runs on the OS it was built on; CI builds the Windows one.
import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync, chmodSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { inject } from "postject";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const out = resolve(process.argv[2] || join(root, "sea"));
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const bundle = join(out, "pointhand-mcp.cjs");
const result = await build({
  entryPoints: [join(root, "dist/index.js")],
  bundle: true,
  platform: "node",
  format: "cjs",
  target: "node22",
  outfile: bundle,
  legalComments: "eof",
  // The server finds the host next to its own file; inside the executable
  // that file is the executable itself.
  banner: { js: "const __pointhand_url = require('node:url').pathToFileURL(__filename).href;" },
  define: { "import.meta.url": "__pointhand_url" },
  logLevel: "warning",
  metafile: true,
});
writeNotices(Object.keys(result.metafile.inputs));

const blob = join(out, "sea-prep.blob");
const config = join(out, "sea-config.json");
writeFileSync(config, JSON.stringify({ main: bundle, output: blob, disableExperimentalSEAWarning: true, useCodeCache: true }));
execFileSync(process.execPath, ["--experimental-sea-config", config], { stdio: "inherit" });

const exe = join(out, process.platform === "win32" ? "pointhand-mcp.exe" : "pointhand-mcp");
copyFileSync(process.execPath, exe);
chmodSync(exe, 0o755);
if (process.platform === "win32") {
  // node.exe is signed by the Node.js project; the injected copy is not, so
  // drop the stale signature when signtool is available (release signing
  // signs the result).
  try {
    execFileSync("signtool", ["remove", "/s", exe], { stdio: "ignore" });
  } catch {
    // signtool is optional here
  }
}
await inject(exe, "NODE_SEA_BLOB", readFileSync(blob), {
  sentinelFuse: "NODE_SEA_FUSE_fce680ab2cc467b6e072b8b5df1996b2",
  machoSegmentName: process.platform === "darwin" ? "NODE_SEA" : undefined,
});
rmSync(blob);
rmSync(config);
rmSync(bundle);
console.log(exe + " " + (statSync(exe).size / 1e6).toFixed(1) + " MB");

// Licences of everything inside the executable: the Node.js runtime and each
// bundled npm package.
function writeNotices(inputs) {
  const packages = new Map();
  for (const file of inputs) {
    const m = file.match(/node_modules\/((?:@[^/]+\/)?[^/]+)\//);
    if (m) packages.set(m[1], join(root, "node_modules", m[1]));
  }
  const parts = ["Third-party software inside pointhand-mcp\n"];
  const nodeDir = dirname(process.execPath);
  const nodeLicense = [join(nodeDir, "LICENSE"), join(nodeDir, "..", "LICENSE")].find((p) => existsSync(p));
  parts.push("== Node.js " + process.version + " (MIT and the licences of its bundled components) ==");
  parts.push(nodeLicense ? readFileSync(nodeLicense, "utf8") : "See https://github.com/nodejs/node/blob/" + process.version + "/LICENSE");
  for (const [name, dir] of [...packages].sort()) {
    const pkg = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    const file = readdirSync(dir).find((f) => /^licen[cs]e/i.test(f));
    parts.push("== " + name + " " + pkg.version + " (" + (pkg.license || "see licence") + ") ==");
    parts.push(file ? readFileSync(join(dir, file), "utf8") : "");
  }
  writeFileSync(join(out, "THIRD_PARTY_NOTICES.txt"), parts.join("\n\n"));
}
