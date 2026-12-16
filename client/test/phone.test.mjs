// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";

import { phoneToolsEnabled } from "../dist/phone.js";
import { listTools } from "../scripts/dump-tool-schemas.mjs";

test("POINTHAND_PHONE=off hides the phone tools; anything else keeps them", () => {
  assert.equal(phoneToolsEnabled({}), true);
  assert.equal(phoneToolsEnabled({ POINTHAND_PHONE: "on" }), true);
  for (const off of ["off", "0", "false", " OFF "]) assert.equal(phoneToolsEnabled({ POINTHAND_PHONE: off }), false);
});

test("the server lists every phone tool with a serial argument", async () => {
  const tools = await listTools();
  const phone = tools.filter((t) => t.name.startsWith("phone_"));
  assert.deepEqual(phone.map((t) => t.name).sort(), [
    "phone_get_elements", "phone_key", "phone_launch_app", "phone_list_apps", "phone_list_devices",
    "phone_long_press", "phone_manina_status", "phone_screenshot", "phone_swipe", "phone_tap", "phone_task", "phone_task_stop", "phone_type",
  ]);
  for (const t of phone.filter((t) => !["phone_list_devices", "phone_task", "phone_task_stop", "phone_manina_status"].includes(t.name))) {
    assert.ok(t.inputSchema.properties.serial, t.name);
  }
  for (const name of ["phone_tap", "phone_type", "phone_launch_app"]) {
    assert.match(phone.find((t) => t.name === name).description, /Password fields, the lock screen/);
  }
});
