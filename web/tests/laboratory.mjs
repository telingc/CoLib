// Disposable HTTP service for panel integration tests. No shared credentials or remote Git.
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const name = process.platform === "win32" ? "colib.exe" : "colib";
export const binary = resolve(
  process.env.COLIB_TEST_BINARY ??
    fileURLToPath(new URL("../../target/debug/" + name, import.meta.url)),
);

export async function laboratory() {
  const socket = createServer();
  socket.listen(0, "127.0.0.1");
  await once(socket, "listening");
  const port = socket.address().port;
  await new Promise((res) => socket.close(res));
  const host = "http://127.0.0.1:" + port;
  const parent = await realpath(tmpdir());
  const cwd = await mkdtemp(join(parent, "colib-workspace-"));
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !/^(COLIB_|GIT_)/i.test(key)),
  );
  Object.assign(env, {
    COLIB_HOST: "127.0.0.1",
    COLIB_PORT: String(port),
    COLIB_PUBLIC_URL: host,
    COLIB_GIT_REMOTE: "",
    COLIB_GIT_AUTO_PUSH: "false",
    COLIB_DATA_DIR: join(cwd, "store"),
    GIT_CONFIG_GLOBAL: join(cwd, ".gitconfig"),
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_TERMINAL_PROMPT: "0",
    GIT_AUTHOR_NAME: "test",
    GIT_AUTHOR_EMAIL: "test@localhost",
    GIT_COMMITTER_NAME: "test",
    GIT_COMMITTER_EMAIL: "test@localhost",
  });
  const options = { cwd, env, windowsHide: true };
  const member = (action, id) =>
    execFileSync(binary, ["member", action, id], {
      ...options,
      encoding: "utf8",
      timeout: 10000,
    });
  const invite = (id) => member("invite", id).trim().split("\n").at(-1);
  const identity = (id) => {
    const result = member("add", id);
    const token = result.match(/clb_[a-z0-9_-]+_[0-9a-f]{40,64}/)?.[0];
    if (!token) throw new Error("Failed to provision disposable member");
    return token;
  };
  let server;
  const start = async () => {
    server = spawn(binary, ["serve"], { ...options, stdio: "ignore" });
    const ready = Promise.race([
      once(server, "error").then(([error]) => {
        throw error;
      }),
      (async () => {
        for (let attempt = 0; attempt < 100; attempt++) {
          if (server.exitCode !== null) throw new Error("Lab server exited");
          try {
            const response = await fetch(host + "/health", { redirect: "error" });
            if (response.ok && (await response.json()).service === "colib") return;
          } catch {
            /* allow startup */
          }
          await delay(50);
        }
        throw new Error("Loopback server unavailable");
      })(),
    ]);
    await ready;
  };
  const stop = async () => {
    if (server?.pid && server.exitCode === null && !server.signalCode) {
      const done = once(server, "exit");
      server.kill();
      await done;
    }
    server = undefined;
  };
  const cleanup = async () => {
    await stop();
    const actual = await realpath(cwd);
    if (actual !== cwd || dirname(actual) !== parent) throw new Error("Unexpected temporary path");
    await rm(actual, { recursive: true, force: true, maxRetries: 4, retryDelay: 70 });
  };
  let seq = 0;
  const request = (token) => async (method, params) => {
    const id = ++seq;
    const response = await fetch(host + "/mcp", {
      method: "POST",
      redirect: "error",
      headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id, method, params }),
      signal: AbortSignal.timeout(12000),
    });
    assert.equal(response.status, 200);
    const rpc = await response.json();
    assert.equal(rpc.id, id);
    assert.ok(!rpc.error);
    return rpc.result;
  };
  return { host, start, stop, cleanup, request, identity, invite, cwd };
}
