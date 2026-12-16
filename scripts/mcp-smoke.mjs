// SPDX-License-Identifier: Apache-2.0
// End-to-end smoke test: talk to the PointHand MCP server over stdio like a real client.
// Usage: node scripts/mcp-smoke.mjs <step> [json-args]
//   steps: tools | windows <query> | state <window_id> | call <tool> <json>
import { Client } from "../client/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import { StdioClientTransport } from "../client/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";
import { writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = resolve(root, ".scratch");
mkdirSync(outDir, { recursive: true });

// POINTHAND_MCP_EXE tests the packaged pointhand-mcp.exe instead of
// client/dist/index.js under this Node.
const packaged = process.env.POINTHAND_MCP_EXE;
const transport = new StdioClientTransport({
  command: packaged || process.execPath,
  args: packaged ? [] : [resolve(root, "client/dist/index.js")],
  env: { ...process.env, POINTHAND_OVERLAY: "0" },
});
const client = new Client({ name: "pointhand-smoke", version: "0.0.1" });
// POINTHAND_SMOKE_TIMEOUT_MS ends a hung run with a clear error instead of
// waiting for the CI job limit.
const limit = Number(process.env.POINTHAND_SMOKE_TIMEOUT_MS || 0);
if (limit > 0) {
  setTimeout(() => {
    console.error("mcp-smoke: no result after " + limit + " ms (step: " + (process.argv[2] || "") + ")");
    process.exit(3);
  }, limit).unref();
}
await client.connect(transport);
if (limit > 0) console.error("mcp-smoke: connected");

function show(result, label) {
  for (const [i, part] of result.content.entries()) {
    if (part.type === "text") {
      console.log(part.text);
    } else if (part.type === "image") {
      const file = resolve(outDir, `${label}-${i}.png`);
      writeFileSync(file, Buffer.from(part.data, "base64"));
      console.log(`[image saved: ${file}]`);
    }
  }
  if (result.isError) console.log("[tool reported isError]");
}

const [step, ...rest] = process.argv.slice(2);
try {
  if (step === "tools") {
    const { tools } = await client.listTools();
    console.log(tools.map((t) => t.name).join("\n"));
    console.log(`(${tools.length} tools)`);
  } else if (step === "call") {
    const [tool, json] = rest;
    const started = performance.now();
    const result = await client.callTool({ name: tool, arguments: json ? JSON.parse(json) : {} });
    show(result, tool);
    console.log(`[${tool}: ${Math.round(performance.now() - started)} ms]`);
  } else {
    console.error("unknown step");
    process.exitCode = 2;
  }
} finally {
  // Through an MSIX app execution alias, closing can wait on the packaged
  // process; do not let that hide a successful result.
  const closed = await Promise.race([
    client.close().then(() => true),
    new Promise((done) => setTimeout(() => done(false), 5000).unref()),
  ]);
  if (!closed) console.error("mcp-smoke: the server did not close within 5 s");
  // Through the alias, a handle can stay open after close and keep Node
  // running; the result is complete here, so exit.
  if (!closed || packaged) process.exit(process.exitCode ?? 0);
}
