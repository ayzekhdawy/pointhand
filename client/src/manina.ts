// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
// Bridge to Manina (https://github.com/Manina-AI/manina), an optional phone agent the user installs
// themselves under its own licence (Business Source License 1.1) and account. PointHand does not bundle,
// copy or download any of Manina: it starts the user's own "manina mcp" and calls its public MCP tools.
import { existsSync } from "node:fs";
import { delimiter, join } from "node:path";

import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import type { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";

export const MANINA_MISSING =
  "Manina is not installed. phone_task and iPhone control use Manina, which you install yourself from https://manina.ai " +
  "(Windows: irm https://manina.ai/install.ps1 | iex), under its own licence and account; then run \"manina login\" and connect the phone " +
  "(\"manina doctor\" says what is missing). PointHand does not bundle Manina. The other phone_* tools work without it on Android.";

export type Command = { command: string; args: string[] };

/** POINTHAND_MANINA: a path to manina(.cmd/.exe), or "off". Otherwise PATH, then %USERPROFILE%\\.manina\\bin. */
export function locateManina(env: NodeJS.ProcessEnv = process.env, exists: (p: string) => boolean = existsSync, windows = process.platform === "win32"): Command | null {
  const set = (env.POINTHAND_MANINA ?? "").trim();
  if (["off", "0", "false"].includes(set.toLowerCase())) return null;
  if (set) return exists(set) ? { command: set, args: ["mcp"] } : null;
  const names = windows ? ["manina.exe", "manina.cmd"] : ["manina"];
  const dirs = (env.PATH ?? env.Path ?? "").split(windows ? ";" : delimiter).filter(Boolean);
  const home = env.USERPROFILE ?? env.HOME;
  if (home) dirs.push(join(home, ".manina", "bin"));
  for (const dir of dirs) {
    for (const name of names) {
      const p = join(dir.replace(/^"|"$/g, ""), name);
      if (exists(p)) return { command: p, args: ["mcp"] };
    }
  }
  return null;
}

type TextResult = { content: Array<{ type: "text"; text: string } | { type: "image"; data: string; mimeType: string }>; isError?: boolean };

export class ManinaBridge {
  private client: Client | null = null;
  private connecting: Promise<Client> | null = null;

  constructor(private readonly locate: () => Command | null = () => locateManina()) {}

  available(): boolean {
    return this.locate() !== null;
  }

  private async connect(): Promise<Client> {
    if (this.client) return this.client;
    if (!this.connecting) {
      this.connecting = (async () => {
        const cmd = this.locate();
        if (!cmd) throw new Error(MANINA_MISSING);
        const transport = new StdioClientTransport({ command: cmd.command, args: cmd.args, stderr: "ignore" });
        const client = new Client({ name: "pointhand", version: "1" });
        transport.onclose = () => { this.client = null; this.connecting = null; };
        await client.connect(transport);
        this.client = client;
        return client;
      })().catch((error: unknown) => { this.connecting = null; throw error; });
    }
    return this.connecting;
  }

  /** Calls one Manina tool; a run can take many minutes, progress keeps it alive. */
  async call(name: string, args: Record<string, unknown>, timeoutMs = 30 * 60_000): Promise<TextResult> {
    const client = await this.connect();
    const result = await client.callTool({ name, arguments: args }, undefined, { timeout: timeoutMs, resetTimeoutOnProgress: true, onprogress: () => {} });
    const content = (Array.isArray(result.content) ? result.content : []) as TextResult["content"];
    return { content, isError: result.isError === true };
  }

  /** Stops Manina's runs (emergency_stop); never throws. */
  async stopAll(): Promise<void> {
    if (!this.client) return;
    try { await this.call("stop", {}, 10_000); } catch { /* best effort */ }
  }

  async close(): Promise<void> {
    const c = this.client;
    this.client = null;
    this.connecting = null;
    if (c) await c.close().catch(() => {});
  }
}

const phone = z.string().regex(/^(android(:[A-Za-z0-9._:\-]+)?|iphone(:[^\s]{1,64})?|simulator(:[A-Za-z0-9-]+)?)$/).optional()
  .describe("Which phone: android, android:SERIAL, iphone, iphone:NAME or simulator:UDID; needed only when several are connected.");

type Gate = (args: Record<string, unknown>) => Promise<{ mode?: string; caption?: string; decision?: unknown }>;

function text(t: string, isError = false): TextResult {
  return { content: [{ type: "text", text: t }], ...(isError ? { isError: true } : {}) };
}

/** phone_task, phone_task_stop and phone_manina_status. */
export function registerManinaTools(server: McpServer, bridge: ManinaBridge, gate: Gate): void {
  server.registerTool("phone_task", {
    description:
      "Do a whole task on a phone (Android or iPhone) with Manina's phone model, which reads the screen and does each step, and wait for it to end. " +
      "Needs Manina installed and signed in by the user (it runs in Manina's cloud and is billed to their Manina account); without it, use the other phone_* tools on Android. " +
      "PointHand judges the goal first like a desktop action: a goal that sends, posts or deletes may ask (Fluid runs it with a caption), paying, ordering and permanent deletes always ask, " +
      "and the lock screen is refused. Manina's own mode follows: it does nothing that sends, pays or deletes unless the goal names it and PointHand allowed it.",
    inputSchema: {
      goal: z.string().min(1).max(1000).describe("The task in plain words with its end state, e.g. \"Turn on Wi-Fi and see it connected\"."),
      steps: z.string().max(4000).optional().describe("Your own steps, one per line, done instead of Manina's plan."),
      max_steps: z.number().int().min(0).max(500).optional().describe("Stop after this many steps (default 100; 0: no limit)."),
      phone,
    },
  }, async (args) => {
    if (!bridge.available()) return text(MANINA_MISSING, true);
    let allowed;
    try {
      allowed = await gate(args);
    } catch (error) {
      return text(error instanceof Error ? error.message : String(error), true);
    }
    const mode = ["ask", "auto", "always"].includes(String(allowed.mode)) ? String(allowed.mode) : "ask";
    const call: Record<string, unknown> = { goal: args.goal, mode };
    if (args.steps) call.steps = args.steps;
    if (args.max_steps !== undefined) call.max_steps = args.max_steps;
    if (args.phone) call.phone = args.phone;
    try {
      const result = await bridge.call("run", call);
      const head = [allowed.caption, `Manina mode: ${mode}`].filter(Boolean).join("\n");
      return { ...result, content: [{ type: "text", text: head }, ...result.content] };
    } catch (error) {
      return text(error instanceof Error ? error.message : String(error), true);
    }
  });

  server.registerTool("phone_task_stop", {
    description: "Stop Manina's running phone task (or the run whose id starts with run). emergency_stop also stops it.",
    inputSchema: { run: z.string().max(64).optional() },
  }, async (args) => {
    if (!bridge.available()) return text(MANINA_MISSING, true);
    try {
      return await bridge.call("stop", args.run ? { run: args.run } : {}, 20_000);
    } catch (error) {
      return text(error instanceof Error ? error.message : String(error), true);
    }
  });

  server.registerTool("phone_manina_status", {
    description: "Whether Manina is installed for phone_task and iPhone control, and the phones it reaches.",
    inputSchema: {},
  }, async () => {
    if (!bridge.available()) return text(JSON.stringify({ installed: false, next: MANINA_MISSING }));
    try {
      const r = await bridge.call("devices", {}, 30_000);
      const body = r.content.map((c) => (c.type === "text" ? c.text : "")).join("\n");
      return text(JSON.stringify({ installed: true, devices: body }));
    } catch (error) {
      return text(JSON.stringify({ installed: true, error: error instanceof Error ? error.message : String(error) }), true);
    }
  });
}
