import { spawn } from "node:child_process";
import readline from "node:readline";
import fs from "node:fs";

export class AcpClient {
  constructor({ command, args = [], env = {}, cwd, recordPath, stderrPath, log = () => {} }) {
    this.command = command;
    this.args = args;
    this.env = env;
    this.cwd = cwd;
    this.recordPath = recordPath;
    this.stderrPath = stderrPath;
    this.log = log;
    this.nextId = 0;
    this.pending = new Map();
    this.t0 = null;
    this.frames = [];
    this.notificationListeners = [];
    this.requestHandlers = new Map();
    this.terminals = new Map();
    this.nextTerminal = 1;
    this.exited = null;
    this.events = [];
  }

  start() {
    this.child = spawn(this.command, this.args, {
      cwd: this.cwd,
      env: { ...process.env, ...this.env },
      stdio: ["pipe", "pipe", "pipe"],
    });
    const stderr = fs.createWriteStream(this.stderrPath);
    this.child.stderr.pipe(stderr);
    this.exited = new Promise((resolve) => {
      this.child.on("exit", (code, signal) => {
        this.event("agent_exit", { code, signal });
        for (const { reject, method } of this.pending.values()) {
          reject(new Error(`agent exited while waiting for ${method}`));
        }
        this.pending.clear();
        resolve({ code, signal });
      });
    });
    const rl = readline.createInterface({ input: this.child.stdout });
    rl.on("line", (line) => this.onLine(line));
  }

  now() {
    if (this.t0 === null) {
      this.t0 = Date.now();
    }
    return Date.now() - this.t0;
  }

  record(dir, msg) {
    const frame = { dir, t_ms: this.now(), msg };
    this.frames.push(frame);
    fs.appendFileSync(this.recordPath, JSON.stringify(frame) + "\n");
  }

  event(kind, data) {
    this.events.push({ t_ms: this.t0 === null ? 0 : Date.now() - this.t0, kind, ...data });
  }

  send(msg) {
    this.record("c2a", msg);
    this.child.stdin.write(JSON.stringify(msg) + "\n");
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject, method });
      this.send({ jsonrpc: "2.0", id, method, params });
    });
  }

  notify(method, params) {
    this.send({ jsonrpc: "2.0", method, params });
  }

  onNotification(listener) {
    this.notificationListeners.push(listener);
  }

  handle(method, handler) {
    this.requestHandlers.set(method, handler);
  }

  onLine(line) {
    let msg;
    try {
      msg = JSON.parse(line);
    } catch {
      this.event("non_json_stdout", { line });
      return;
    }
    this.record("a2c", msg);
    const isResponse = msg.id !== undefined && msg.method === undefined;
    if (isResponse) {
      const entry = this.pending.get(msg.id);
      if (!entry) {
        this.event("orphan_response", { id: msg.id });
        return;
      }
      this.pending.delete(msg.id);
      if (msg.error) {
        const err = new Error(`${entry.method} failed: ${JSON.stringify(msg.error)}`);
        err.rpc = msg.error;
        entry.reject(err);
      } else {
        entry.resolve(msg.result);
      }
      return;
    }
    if (msg.id !== undefined) {
      this.onAgentRequest(msg);
      return;
    }
    for (const listener of this.notificationListeners) {
      listener(msg);
    }
  }

  async onAgentRequest(msg) {
    const handler = this.requestHandlers.get(msg.method) ?? this.builtinHandler(msg.method);
    this.event("agent_request", { method: msg.method, id: msg.id });
    if (!handler) {
      this.send({ jsonrpc: "2.0", id: msg.id, error: { code: -32601, message: `Method not found: ${msg.method}` } });
      return;
    }
    try {
      const result = await handler(msg.params ?? {}, msg);
      this.send({ jsonrpc: "2.0", id: msg.id, result });
    } catch (err) {
      this.send({ jsonrpc: "2.0", id: msg.id, error: { code: err.code ?? -32603, message: String(err.message ?? err) } });
    }
  }

  builtinHandler(method) {
    switch (method) {
      case "terminal/create":
        return (p) => this.terminalCreate(p);
      case "terminal/output":
        return (p) => this.terminalOutput(p);
      case "terminal/wait_for_exit":
        return (p) => this.terminalWait(p);
      case "terminal/kill":
        return (p) => this.terminalKill(p);
      case "terminal/release":
        return (p) => this.terminalRelease(p);
      default:
        return null;
    }
  }

  terminalCreate(params) {
    const terminalId = `term_${this.nextTerminal++}`;
    const hasArgs = Array.isArray(params.args) && params.args.length > 0;
    const command = hasArgs ? params.command : "/bin/sh";
    const args = hasArgs ? params.args : ["-c", params.command];
    const env = Object.fromEntries((params.env ?? []).map(({ name, value }) => [name, value]));
    const limit = params.outputByteLimit ?? 1024 * 1024;
    const child = spawn(command, args, {
      cwd: params.cwd ?? this.cwd,
      env: { ...process.env, ...env },
      stdio: ["ignore", "pipe", "pipe"],
    });
    const term = { child, output: Buffer.alloc(0), truncated: false, exit: null, limit };
    term.exitPromise = new Promise((resolve) => {
      child.on("exit", (exitCode, signal) => {
        term.exit = { exitCode, signal };
        this.event("terminal_exit", { terminalId, exitCode, signal });
        resolve(term.exit);
      });
      child.on("error", (err) => {
        term.output = Buffer.concat([term.output, Buffer.from(String(err))]);
        term.exit = { exitCode: 127, signal: null };
        resolve(term.exit);
      });
    });
    const append = (chunk) => {
      term.output = Buffer.concat([term.output, chunk]);
      if (term.output.length > term.limit) {
        let start = term.output.length - term.limit;
        while (start < term.output.length && (term.output[start] & 0xc0) === 0x80) {
          start++;
        }
        term.output = term.output.subarray(start);
        term.truncated = true;
      }
    };
    child.stdout.on("data", append);
    child.stderr.on("data", append);
    this.terminals.set(terminalId, term);
    this.event("terminal_create", { terminalId, command: params.command, args: params.args ?? [], cwd: params.cwd ?? null });
    return { terminalId };
  }

  term(params) {
    const term = this.terminals.get(params.terminalId);
    if (!term) {
      const err = new Error(`unknown terminal ${params.terminalId}`);
      err.code = -32602;
      throw err;
    }
    return term;
  }

  terminalOutput(params) {
    const term = this.term(params);
    const result = { output: term.output.toString("utf8"), truncated: term.truncated };
    if (term.exit) {
      result.exitStatus = term.exit;
    }
    return result;
  }

  async terminalWait(params) {
    const term = this.term(params);
    return await term.exitPromise;
  }

  terminalKill(params) {
    const term = this.term(params);
    if (!term.exit) {
      term.child.kill("SIGTERM");
    }
    return {};
  }

  terminalRelease(params) {
    const term = this.term(params);
    if (!term.exit) {
      term.child.kill("SIGKILL");
    }
    this.terminals.delete(params.terminalId);
    this.event("terminal_release", { terminalId: params.terminalId });
    return {};
  }

  async stop(graceMs = 3000) {
    try {
      this.child.stdin.end();
    } catch {}
    const timer = new Promise((resolve) => setTimeout(() => resolve("timeout"), graceMs));
    const result = await Promise.race([this.exited, timer]);
    if (result === "timeout") {
      this.child.kill("SIGTERM");
      const second = await Promise.race([this.exited, new Promise((r) => setTimeout(() => r("timeout"), graceMs))]);
      if (second === "timeout") {
        this.child.kill("SIGKILL");
        await this.exited;
      }
    }
    for (const term of this.terminals.values()) {
      if (!term.exit) {
        term.child.kill("SIGKILL");
      }
    }
  }
}
