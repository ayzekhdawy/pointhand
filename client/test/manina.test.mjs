// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";

import { MANINA_MISSING, ManinaBridge, locateManina, registerManinaTools } from "../dist/manina.js";

const fixture = join(fileURLToPath(new URL(".", import.meta.url)), "fixtures", "fake-manina.mjs");
const fake = () => ({ command: process.execPath, args: [fixture] });

test("locateManina: override, PATH, the installer's folder, off", () => {
  const has = (set) => (p) => set.has(p);
  assert.deepEqual(locateManina({ POINTHAND_MANINA: "C:/m/manina.cmd" }, has(new Set(["C:/m/manina.cmd"])), true), { command: "C:/m/manina.cmd", args: ["mcp"] });
  assert.equal(locateManina({ POINTHAND_MANINA: "off" }, () => true, true), null);
  assert.equal(locateManina({ POINTHAND_MANINA: "C:/nope.cmd" }, () => false, true), null);
  const inPath = join("C:/tools", "manina.cmd");
  assert.equal(locateManina({ PATH: "C:/x;C:/tools" }, has(new Set([inPath])), true).command, inPath);
  const home = join("C:/Users/a", ".manina", "bin", "manina.cmd");
  assert.equal(locateManina({ PATH: "", USERPROFILE: "C:/Users/a" }, has(new Set([home])), true).command, home);
  assert.equal(locateManina({ PATH: "" }, () => false, true), null);
});

async function connect(bridge, gate) {
  const server = new McpServer({ name: "t", version: "0" });
  registerManinaTools(server, bridge, gate);
  const [a, b] = InMemoryTransport.createLinkedPair();
  await server.connect(a);
  const client = new Client({ name: "t", version: "0" });
  await client.connect(b);
  return { client, close: async () => { await client.close(); await server.close(); await bridge.close(); } };
}

test("phone_task passes the goal and the mode PointHand allowed to Manina", async () => {
  const seen = [];
  const { client, close } = await connect(new ManinaBridge(fake), async (args) => { seen.push(args); return { mode: "auto", caption: "PointHand → Manina: send" }; });
  try {
    const r = await client.callTool({ name: "phone_task", arguments: { goal: "Send hi to Ayşe", phone: "android:FAKE0001" } });
    const all = r.content.map((c) => c.text).join("\n");
    assert.notEqual(r.isError, true);
    assert.match(all, /Manina mode: auto/);
    assert.match(all, /RUN \{"goal":"Send hi to Ayşe","mode":"auto","phone":"android:FAKE0001"\}/);
    assert.equal(seen.length, 1);
    const status = await client.callTool({ name: "phone_manina_status", arguments: {} });
    assert.match(status.content[0].text, /"installed":true/);
    const stop = await client.callTool({ name: "phone_task_stop", arguments: {} });
    assert.equal(stop.content[0].text, "stopped");
  } finally {
    await close();
  }
});

test("a refused or rejected goal never reaches Manina", async () => {
  const { client, close } = await connect(new ManinaBridge(fake), async () => { throw new Error("rejected_by_user: the user said no. Nothing was done on the phone."); });
  try {
    const r = await client.callTool({ name: "phone_task", arguments: { goal: "Buy AirPods" } });
    assert.equal(r.isError, true);
    assert.match(r.content[0].text, /^rejected_by_user/);
  } finally {
    await close();
  }
});

test("an unknown mode from the gate falls back to ask", async () => {
  const { client, close } = await connect(new ManinaBridge(fake), async () => ({ mode: "yolo" }));
  try {
    const r = await client.callTool({ name: "phone_task", arguments: { goal: "Open Settings" } });
    assert.match(r.content.map((c) => c.text).join("\n"), /"mode":"ask"/);
  } finally {
    await close();
  }
});

test("without Manina, phone_task explains how to install it", async () => {
  const { client, close } = await connect(new ManinaBridge(() => null), async () => ({ mode: "ask" }));
  try {
    const r = await client.callTool({ name: "phone_task", arguments: { goal: "Open Settings" } });
    assert.equal(r.isError, true);
    assert.equal(r.content[0].text, MANINA_MISSING);
    const s = await client.callTool({ name: "phone_manina_status", arguments: {} });
    assert.match(s.content[0].text, /"installed":false/);
  } finally {
    await close();
  }
});
