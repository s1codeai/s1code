import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const agentDir = process.env.PI_CODING_AGENT_DIR?.replace(/^~(?=$|[\\/])/, homedir()) ?? join(homedir(), ".pi", "agent");

function signedIn() {
  try {
    return Object.keys(JSON.parse(readFileSync(join(agentDir, "auth.json"), "utf8")));
  } catch {
    return [];
  }
}

export default function signIn(pi) {
  let watching;
  pi.on("session_start", (_event, ctx) => {
    const before = new Set(signedIn());
    clearInterval(watching);
    watching = setInterval(() => {
      if (signedIn().some((provider) => !before.has(provider))) ctx.shutdown();
    }, 1000);
    ctx.ui.setEditorText("/login");
    setTimeout(() => process.stdin.emit("data", "\r"), 0);
  });
  pi.on("model_select", (_event, ctx) => ctx.shutdown());
  pi.on("session_shutdown", () => clearInterval(watching));
}
