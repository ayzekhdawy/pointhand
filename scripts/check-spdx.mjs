// SPDX-License-Identifier: Apache-2.0
// Fails when a source file in the checked directories lacks an SPDX license line.
// Usage: node scripts/check-spdx.mjs [--fix]
//   --fix adds the header to files that miss it (after a shebang line, if any).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const LICENSE_ID = "Apache-2.0";
export const ROOTS = [
  "crates",
  "host",
  "client/src",
  "client/test",
  "pointhand",
  "scripts",
  "tests",
  "app/src",
  "app/src-tauri/src",
  "voice",
];
// Extension -> comment prefix.
export const COMMENT = {
  ".rs": "//",
  ".ts": "//",
  ".tsx": "//",
  ".js": "//",
  ".mjs": "//",
  ".cjs": "//",
  ".py": "#",
  ".ps1": "#",
  ".toml": "#",
  ".css": ["/*", "*/"],
};
const SKIP_DIRS = new Set(["node_modules", "dist", "target", "__pycache__", ".venv", "gen"]);
const HEADER_WINDOW = 5; // lines searched for the SPDX tag

export function hasSpdx(text) {
  return text
    .split(/\r?\n/, HEADER_WINDOW)
    .some((line) => line.includes("SPDX-License-Identifier: " + LICENSE_ID));
}

/** One comment line in the file's syntax. */
export function commentLine(ext, body) {
  const syntax = COMMENT[ext];
  if (!syntax) throw new Error("no comment syntax for " + ext);
  return Array.isArray(syntax) ? syntax[0] + " " + body + " " + syntax[1] : syntax + " " + body;
}

/** Prepend the SPDX line (and optional extra lines, e.g. copyright) after a shebang. */
export function addSpdx(text, ext, extraLines = []) {
  const eolGuess = text.includes("\r\n") ? "\r\n" : "\n";
  const header = [commentLine(ext, "SPDX-License-Identifier: " + LICENSE_ID)]
    .concat(extraLines.map((line) => commentLine(ext, line)))
    .join(eolGuess);
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const bom = text.startsWith("\uFEFF") ? "\uFEFF" : "";
  const body = bom ? text.slice(1) : text;
  if (body.startsWith("#!")) {
    const nl = body.indexOf("\n");
    if (nl === -1) return bom + body + eol + header + eol;
    return bom + body.slice(0, nl + 1) + header + eol + body.slice(nl + 1);
  }
  return bom + header + eol + body;
}

export function* walk(dir) {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (SKIP_DIRS.has(entry.name)) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) yield* walk(full);
    else if (COMMENT[path.extname(entry.name)] && !entry.name.endsWith(".d.ts")) yield full;
  }
}

export function check(repoRoot, roots = ROOTS, { fix = false } = {}) {
  const missing = [];
  for (const root of roots) {
    for (const file of walk(path.join(repoRoot, root))) {
      const text = fs.readFileSync(file, "utf8");
      if (hasSpdx(text)) continue;
      if (fix) fs.writeFileSync(file, addSpdx(text, path.extname(file)));
      else missing.push(path.relative(repoRoot, file).split(path.sep).join("/"));
    }
  }
  return missing;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const fix = process.argv.includes("--fix");
  const missing = check(repoRoot, ROOTS, { fix });
  if (missing.length) {
    console.error("Missing 'SPDX-License-Identifier: " + LICENSE_ID + "' in " + missing.length + " file(s):");
    for (const f of missing) console.error("  " + f);
    console.error("Run: node scripts/check-spdx.mjs --fix");
    process.exit(1);
  }
  console.log("SPDX check passed (" + ROOTS.join(", ") + ").");
}
