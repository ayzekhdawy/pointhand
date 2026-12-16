// SPDX-License-Identifier: Apache-2.0
// Writes the MCP tool list (names, descriptions, input schemas) exactly as an
// MCP client sees it, by starting the built server and calling tools/list.
// The agent crate embeds the result; client/test/tool-schemas.test.mjs fails
// when the committed file no longer matches the server.
//
//   cd client && npm run build && node scripts/dump-tool-schemas.mjs [out.json]
import { spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
export const SCHEMA_FILE = resolve(here, "../../crates/pointhand-agent/tools.json");

export async function listTools() {
  const child = spawn(process.execPath, [resolve(here, "../dist/index.js")], {
    stdio: ["pipe", "pipe", "inherit"],
    // tools/list never starts the host, so any existing file satisfies the lookup.
    env: { ...process.env, POINTHAND_UPDATE_CHECK: "0", POINTHAND_SHELL: "readonly", POINTHAND_HOST: process.execPath },
  });
  let buf = "";
  const pending = new Map();
  child.stdout.on("data", (d) => {
    buf += d;
    let i;
    while ((i = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, i);
      buf = buf.slice(i + 1);
      if (!line.trim()) continue;
      const msg = JSON.parse(line);
      pending.get(msg.id)?.(msg);
    }
  });
  const call = (id, method, params) =>
    new Promise((res) => {
      pending.set(id, res);
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  try {
    await call(1, "initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "schema-dump", version: "1" },
    });
    child.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");
    const list = await call(2, "tools/list", {});
    return list.result.tools
      .map((t) => ({ name: t.name, description: t.description ?? "", inputSchema: t.inputSchema }))
      .sort((a, b) => a.name.localeCompare(b.name));
  } finally {
    child.kill();
  }
}

export function render(tools) {
  return JSON.stringify(tools, null, 2) + "\n";
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const out = process.argv[2] ? resolve(process.argv[2]) : SCHEMA_FILE;
  writeFileSync(out, render(await listTools()));
  console.log("wrote " + out);
}
