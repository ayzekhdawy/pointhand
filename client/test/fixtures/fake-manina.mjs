// SPDX-License-Identifier: Apache-2.0
// A stand-in for "manina mcp" in tests: the same tool names, answers that echo the call.
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";

const server = new McpServer({ name: "fake-manina", version: "0" });
server.registerTool("run", {
  inputSchema: { goal: z.string(), steps: z.string().optional(), mode: z.enum(["ask", "auto", "always"]).optional(), max_steps: z.number().optional(), phone: z.string().optional() },
}, async (args) => ({ content: [{ type: "text", text: "RUN " + JSON.stringify(args) }] }));
server.registerTool("stop", { inputSchema: { run: z.string().optional() } }, async () => ({ content: [{ type: "text", text: "stopped" }] }));
server.registerTool("devices", { inputSchema: {} }, async () => ({ content: [{ type: "text", text: "android:FAKE0001 Fake Phone ready" }] }));
await server.connect(new StdioServerTransport());
