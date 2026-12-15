// SPDX-License-Identifier: Apache-2.0
// The agent crate embeds crates/pointhand-agent/tools.json. This fails when the
// MCP server's tool names, descriptions or input schemas change without that
// file being regenerated (node scripts/dump-tool-schemas.mjs).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { listTools, render, SCHEMA_FILE } from "../scripts/dump-tool-schemas.mjs";

test("agent tool schemas match the MCP server", async () => {
  const live = render(await listTools());
  const committed = readFileSync(SCHEMA_FILE, "utf8").replace(/\r\n/g, "\n");
  assert.equal(committed, live, "run: cd client && npm run build && node scripts/dump-tool-schemas.mjs");
});
