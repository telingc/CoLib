// Local-only rehearsal. A fresh identity, signer, user profile and service per run.
// This file never reads the operator's credentials or connects to their real group.
import { createHash, randomBytes } from "node:crypto";
import { execFile, execFileSync, spawn } from "node:child_process";
import { createServer } from "node:http";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { mkdtemp, mkdir, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

const project = fileURLToPath(new URL("../../", import.meta.url));
const loopback = "127.0.0.1";
const exe = promisify(execFile);
const hash = (b) => createHash("sha256").update(b).digest("hex");

export async function startXavierLab() {
  if (process.platform !== "win32") throw new Error("This rehearsal uses the Windows installer.");
  const target = await realpath(join(project, "target"));
  const binary = resolve(process.env.COLIB_TEST_BINARY || join(target, "debug", "colib.exe"));
  if (!existsSync(binary)) throw new Error("Build colib.exe first with cargo build --locked.");
  const dir = await mkdtemp(join(target, "xlab-"));
  const home = join(dir, "user"),
    store = join(dir, "store"),
    release = join(store, "client-release");
  const state = join(home, ".colib");
  const updater = join(state, "updater", "CoLib-Setup.exe");
  const marker = join(home, ".colib-simulation");
  const id = randomBytes(24).toString("hex");
  let service, server, closing, ended;
  const stopped = new Promise((resolve) => {
    ended = resolve;
  });
  async function stop() {
    if (closing) return closing;
    return (closing = (async () => {
      if (server?.listening) {
        server.close();
        server.closeAllConnections();
      }
      if (service?.pid && service.exitCode === null && !service.signalCode) {
        const exit = once(service, "exit");
        service.kill();
        await exit;
      }
      if (
        (await realpath(dir)) !== dir ||
        dirname(dir) !== target ||
        !(await readFile(marker, "utf8")).includes(id)
      )
        throw Error("The temporary directory changed. Refusing to remove it.");
      await rm(dir, { recursive: true, force: false, maxRetries: 6, retryDelay: 400 });
      ended();
    })());
  }
  await mkdir(home);
  await writeFile(marker, id);
  try {
    await mkdir(join(home, ".codex"));
    await mkdir(join(home, ".gemini"));
    const socket = createServer();
    socket.listen(0, loopback);
    await once(socket, "listening");
    const port = socket.address().port;
    const origin = "http://" + loopback + ":" + port;
    await new Promise((r) => socket.close(r));
    const env = Object.fromEntries(
      Object.entries(process.env).filter(([k]) => !/^(COLIB_|GIT_|CODEX_|PSModulePath$)/i.test(k)),
    );
    Object.assign(env, {
      COLIB_HOST: loopback,
      COLIB_PORT: String(port),
      COLIB_PUBLIC_URL: origin,
      COLIB_GIT_AUTO_PUSH: "false",
      COLIB_GIT_REMOTE: "",
      COLIB_DATA_DIR: store,
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_CONFIG_GLOBAL: join(dir, "empty.gitconfig"),
      GIT_TERMINAL_PROMPT: "0",
      CODEX_HOME: join(home, ".codex"),
      HOME: home,
      NO_PROXY: loopback,
    });
    const opts = { cwd: dir, env, windowsHide: true };
    const run = (program, args) => exe(program, args, { ...opts, timeout: 60000 });
    await run("powershell.exe", [
      "-NoProfile",
      "-NonInteractive",
      "-ExecutionPolicy",
      "RemoteSigned",
      "-File",
      join(project, "scripts", "Build-Windows.ps1"),
      "-LabHome",
      home,
      "-Binary",
      binary,
      "-Url",
      origin,
      "-OutDir",
      release,
    ]);
    const setup = join(release, "CoLib-Setup.exe");
    const fingerprint = hash(await readFile(setup));
    const localAccount = async (...args) =>
      (await run(binary, ["member", "add", ...args])).stdout.match(
        /clb_[a-z0-9_-]+_[0-9a-f]{40}/,
      )[0];
    const current = JSON.parse(await readFile(join(release, "release.json"), "utf8")).version;
    const admin = await localAccount("conway", "--name", "Conway", "--admin");
    const old = await localAccount("xavier", "--name", "Xavier");
    async function launchService() {
      service = spawn(binary, ["serve"], { ...opts, stdio: "ignore" });
      for (let attempt = 0; attempt < 120; attempt++) {
        if (service.exitCode !== null) throw new Error("The temporary service exited.");
        try {
          if ((await fetch(origin + "/health", { redirect: "error" })).ok) return;
        } catch {}
        await delay(60);
      }
      throw Error("Temporary service unavailable.");
    }
    await launchService();
    const rpc = async (token, method, params, clientVersion) => {
      const response = await fetch(origin + "/mcp", {
        method: "POST",
        redirect: "error",
        signal: AbortSignal.timeout(12000),
        headers: {
          "Content-Type": "application/json",
          Authorization: "Bearer " + token,
          "X-CoLib-Client": "Codex",
          "X-CoLib-Version": clientVersion || current,
        },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
      });
      if (response.status === 401) return null;
      if (!response.ok) throw Error("Test MCP unavailable");
      return (await response.json()).result;
    };
    const adminCall = (name, args = {}) => rpc(admin, "tools/call", { name, arguments: args });
    const panel = (await rpc(admin, "resources/read", { uri: "ui://colib/panel.html" })).contents[0]
      .text;
    async function status() {
      const version = existsSync(join(state, "installation.json"))
        ? JSON.parse(await readFile(join(state, "installation.json"), "utf8")).version
        : null;
      const fresh = version
        ? JSON.parse(await readFile(join(state, "credentials.json"), "utf8")).token
        : null;
      const authorized = async (token, v) => !!(await rpc(token, "tools/list", {}, v));
      return {
        old: await authorized(old, "0.5.1"),
        active: fresh ? await authorized(fresh, version) : false,
        installed: version,
        latest: current,
        enabled: existsSync(join(state, "updater", "simulate-login.enabled")),
      };
    }
    async function login() {
      if (!existsSync(updater) || hash(await readFile(updater)) !== fingerprint)
        throw Error("Finish setup first.");
      await run(updater, ["--auto"]);
      return status();
    }
    const page = await readFile(new URL("xavier-lab.html", import.meta.url), "utf8");
    let base;
    const prefix = "/" + id + "/";
    server = createServer(async (req, res) => {
      res.setHeader("Cache-Control", "no-store");
      res.setHeader("Referrer-Policy", "no-referrer");
      res.setHeader("X-Frame-Options", "SAMEORIGIN");
      res.setHeader("X-Content-Type-Options", "nosniff");
      res.setHeader(
        "Content-Security-Policy",
        "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-src 'self'; connect-src 'self'; img-src data:; frame-ancestors 'self'",
      );
      try {
        if (req.headers.host !== new URL(base).host || !req.url.startsWith(prefix))
          return res.writeHead(404).end();
        const path = req.url.slice(prefix.length);
        if (req.method === "GET" && (path === "" || path === "app")) {
          res.setHeader("Content-Type", "text/html; charset=utf-8");
          return res.end(path ? panel : page.replace("{{origin}}", origin));
        }
        if (
          req.method !== "POST" ||
          req.headers.origin !== base ||
          req.headers["content-type"] !== "application/json"
        )
          return res.writeHead(403).end();
        let body = "";
        for await (const part of req) {
          body += part;
          if (body.length > 16384) throw Error("Body too large");
        }
        const payload = JSON.parse(body);
        let data;
        switch (path) {
          case "tool":
            if (!["app_sync", "dashboard", "app_invite"].includes(payload.name))
              throw Error("Unavailable in the lab.");
            data = await adminCall(payload.name, payload.arguments);
            break;
          case "status":
            data = await status();
            break;
          case "login":
            data = await login();
            break;
          case "finish":
            data = { ok: true };
            setTimeout(() => void stop(), 250);
            break;
          default:
            return res.writeHead(404).end();
        }
        res.setHeader("Content-Type", "application/json");
        res.end(JSON.stringify(data));
      } catch {
        res.writeHead(400).end();
      }
    });
    server.listen(0, loopback);
    await once(server, "listening");
    base = "http://" + loopback + ":" + server.address().port;
    return {
      url: base + prefix,
      origin,
      home,
      setup,
      updater,
      state,
      release,
      run,
      status,
      login,
      stop,
      stopped,
      adminCall,
      // Node test fixture only. The browser bridge never receives this credential.
      async prepareExistingAdmin() {
        await mkdir(state, { recursive: true });
        await writeFile(
          join(state, "credentials.json"),
          JSON.stringify({ member_id: "conway", url: origin, token: admin }),
          { flag: "wx" },
        );
      },
      async restart() {
        const exit = once(service, "exit");
        service.kill();
        await exit;
        await launchService();
      },
    };
  } catch (err) {
    await stop();
    throw err;
  }
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  const lab = await startXavierLab();
  console.log(
    "CoLib Local Lab | Xavier\n" +
      lab.url +
      "\nKeep this window open. Use Finish in the page or Ctrl+C to clean up.",
  );
  for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.once(signal, () => void lab.stop());
  // Interactive launch is explicit in the desktop .cmd entry point only.
  if (process.argv.includes("--open")) {
    execFileSync(
      "powershell.exe",
      ["-NoProfile", "-Command", "Start-Process -FilePath '" + lab.url + "'"],
      { windowsHide: true },
    );
  }
  await lab.stopped;
}
