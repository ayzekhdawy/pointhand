// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
// Phone tools: an Android phone over adb, judged by the same R0-R3 rules as the desktop.
import type { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";

type Run = (method: string, params: unknown, timeoutMs?: number) => Promise<{
  content: Array<{ type: "text"; text: string } | { type: "image"; data: string; mimeType: string } | { type: "audio"; data: string; mimeType: string }>;
  isError?: boolean;
}>;

/** POINTHAND_PHONE: on (default) | off. Off hides the phone tools. */
export function phoneToolsEnabled(env: NodeJS.ProcessEnv = process.env): boolean {
  const v = (env.POINTHAND_PHONE ?? "").trim().toLowerCase();
  return !["off", "0", "false"].includes(v);
}

const serial = z.string().min(1).max(128).optional().describe("Phone serial from phone_list_devices; needed only when several phones are connected.");
const coord = z.number().int().min(0).max(20000);

const RULES =
  "PointHand's phone policy judges it first, like the same action on the desktop: a tap on a send, delete, share or confirm button, Enter or a line break in a messaging app, opening an app, " +
  "or anything in a banking or payment app may ask the user in a Windows dialog (no answer means no); in Fluid mode most of these run with a caption, but money and permanent deletes still ask. " +
  "Password fields, the lock screen, password managers and Android permission prompts are always refused.";

export function registerPhoneTools(server: McpServer, run: Run, confirmMs: number): void {
  const act = 30_000 + confirmMs;

  server.registerTool("phone_list_devices", {
    description: "List the Android phones this PC reaches over adb (USB or Wireless debugging), with their state (device = ready, unauthorized = tap Allow on the phone) and the adb in use.",
    inputSchema: {},
  }, async () => run("phone_list_devices", {}));

  server.registerTool("phone_screenshot", {
    description: "Take a screenshot of the phone's screen. Returns the picture, its size and the app in front; x and y for phone_tap are pixels of this picture.",
    inputSchema: { serial },
  }, async (args) => run("phone_screenshot", args, 40_000));

  server.registerTool("phone_get_elements", {
    description: "List the elements on the phone's screen from Android's accessibility tree: label, role, centre x/y, bounds and flags (clickable, editable, focused, password). Prefer tapping by text or these centres over guessing from the picture.",
    inputSchema: { serial },
  }, async (args) => run("phone_get_elements", args, 40_000));

  server.registerTool("phone_list_apps", {
    description: "List installed apps' package names on the phone (third-party apps, or all with all=true), for phone_launch_app.",
    inputSchema: { serial, all: z.boolean().optional().describe("Include system apps.") },
  }, async (args) => run("phone_list_apps", args));

  server.registerTool("phone_tap", {
    description: "Tap the phone's screen at x, y (pixels of the latest phone_screenshot), or the element whose label matches text. " + RULES,
    inputSchema: {
      serial,
      x: coord.optional(),
      y: coord.optional(),
      text: z.string().min(1).max(200).optional().describe("Tap the visible element with this label (exact match first, then one that contains it)."),
    },
  }, async (args) => run("phone_tap", args, act));

  server.registerTool("phone_long_press", {
    description: "Press and hold on the phone's screen at x, y or on the element labelled text. " + RULES,
    inputSchema: {
      serial,
      x: coord.optional(),
      y: coord.optional(),
      text: z.string().min(1).max(200).optional(),
      ms: z.number().int().min(300).max(5000).optional().describe("How long to hold (default 700)."),
    },
  }, async (args) => run("phone_long_press", args, act));

  server.registerTool("phone_swipe", {
    description: "Swipe on the phone: by direction across the middle of the screen (up scrolls the content up), or from x, y to to_x, to_y. " + RULES,
    inputSchema: {
      serial,
      direction: z.enum(["up", "down", "left", "right"]).optional(),
      x: coord.optional(),
      y: coord.optional(),
      to_x: coord.optional(),
      to_y: coord.optional(),
      ms: z.number().int().min(50).max(5000).optional().describe("Duration (default 300)."),
    },
  }, async (args) => run("phone_swipe", args, act));

  server.registerTool("phone_type", {
    description: "Type text into the focused field on the phone; a line break presses Enter. Plain ASCII works everywhere; Turkish letters and emoji need the ADB Keyboard app on the phone. " + RULES,
    inputSchema: { serial, text: z.string().min(1).max(4000) },
  }, async (args) => run("phone_type", args, act));

  server.registerTool("phone_key", {
    description: "Press a phone key: back, home, recents, enter, backspace, delete, tab, escape, space, up, down, left, right, search, menu, volume_up, volume_down, mute, wakeup, sleep, notifications. " + RULES,
    inputSchema: { serial, key: z.string().min(1).max(40) },
  }, async (args) => run("phone_key", args, act));

  server.registerTool("phone_launch_app", {
    description: "Open an app on the phone by package name (see phone_list_apps), for example com.android.settings. " + RULES,
    inputSchema: { serial, package: z.string().min(3).max(255) },
  }, async (args) => run("phone_launch_app", args, act));
}
