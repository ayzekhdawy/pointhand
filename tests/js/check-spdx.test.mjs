// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ROOTS, addSpdx, check, hasSpdx } from "../../scripts/check-spdx.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

// Runs the repository-wide check inside the existing CI step (node --test tests/js/*.test.mjs).
test("every source file in the checked directories has an SPDX line", () => {
  assert.deepEqual(check(repoRoot, ROOTS), [], "run: node scripts/check-spdx.mjs --fix");
});

test("adds a header in the file's comment syntax", () => {
  assert.equal(addSpdx("fn main() {}\n", ".rs"), "// SPDX-License-Identifier: Apache-2.0\nfn main() {}\n");
  assert.equal(addSpdx('"""doc"""\n', ".py"), '# SPDX-License-Identifier: Apache-2.0\n"""doc"""\n');
  assert.equal(addSpdx("param()\r\n", ".ps1"), "# SPDX-License-Identifier: Apache-2.0\r\nparam()\r\n");
});

test("uses block comments for CSS and adds extra lines", () => {
  assert.equal(
    addSpdx("a {}\n", ".css", ["Copyright X"]),
    "/* SPDX-License-Identifier: Apache-2.0 */\n/* Copyright X */\na {}\n",
  );
});

test("keeps a shebang on the first line", () => {
  const out = addSpdx("#!/usr/bin/env node\nconsole.log(1);\n", ".ts");
  assert.equal(out, "#!/usr/bin/env node\n// SPDX-License-Identifier: Apache-2.0\nconsole.log(1);\n");
  assert.ok(hasSpdx(out));
});

test("only the first lines count", () => {
  const late = "\n".repeat(10) + "// SPDX-License-Identifier: Apache-2.0\n";
  assert.equal(hasSpdx(late), false);
});

test("check reports and fixes missing headers", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "spdx-"));
  try {
    fs.mkdirSync(path.join(dir, "src", "node_modules"), { recursive: true });
    fs.writeFileSync(path.join(dir, "src", "a.mjs"), "export const a = 1;\n");
    fs.writeFileSync(path.join(dir, "src", "b.py"), "# SPDX-License-Identifier: Apache-2.0\nx = 1\n");
    fs.writeFileSync(path.join(dir, "src", "data.json"), "{}\n");
    fs.writeFileSync(path.join(dir, "src", "node_modules", "dep.js"), "x\n");
    assert.deepEqual(check(dir, ["src"]), ["src/a.mjs"]);
    assert.deepEqual(check(dir, ["src"], { fix: true }), []);
    assert.deepEqual(check(dir, ["src"]), []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
