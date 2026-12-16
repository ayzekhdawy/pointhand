// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const server = fileURLToPath(new URL("../dist/index.js", import.meta.url));

test("the server exits when the client closes its stdin", async () => {
  // POINTHAND_HOST only has to exist; no tool is called, so it never starts.
  const child = spawn(process.execPath, [server], {
    env: { ...process.env, POINTHAND_HOST: process.execPath, POINTHAND_OVERLAY: "0" },
    stdio: ["pipe", "ignore", "ignore"],
  });
  const exited = new Promise((done) => child.once("exit", (code) => done(code)));
  await new Promise((r) => setTimeout(r, 500));
  assert.equal(child.exitCode, null, "still serving while stdin is open");
  child.stdin.end();
  const timer = new Promise((done) => setTimeout(() => done("timeout"), 4000));
  const code = await Promise.race([exited, timer]);
  if (code === "timeout") child.kill();
  assert.equal(code, 0);
});
