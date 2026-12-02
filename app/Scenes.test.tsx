import { expect, open, test } from "nsh/test";

const namedScenes: [string, string][] = [
  ["approval", "Fix the failing parser test"],
  ["approvals", "/approvals"],
  ["attach", "notes.md"],
  ["auth", "Starting the next request."],
  ["commit", "/commit"],
  ["context", "1200 / 200000 tokens"],
  ["delegate-running", "Sandbox approvals"],
  ["delegate-done", "Received the delegated task update."],
  ["inbox-pending", "/inbox"],
  ["delegate", "Received the delegated task update."],
  ["edit", "/edit"],
  ["error", "Starting the next request."],
  ["exit", "/exit"],
  ["help", "Presentation"],
  ["inbox", "Received the delegated task update."],
  ["markdown", "Parser review"],
  ["max-requests", "max_turn_requests"],
  ["max-tokens", "max_tokens"],
  ["parser", "/parser"],
  ["plan", "parser suite"],
  ["profile", "permission_modes"],
  ["push", "/push"],
  ["question", "No extra cases"],
  ["rate-limit", "Starting the next request."],
  ["refusal", "refusal"],
  ["render", "Render samples"],
  ["reset", "/reset"],
  ["steer", "Following the updated request"],
  ["stream", "/stream"],
  ["stress", "/stress"],
  ["tools", "/tools"],
  ["tools-rich", "One command failed."],
  ["tour", "Run the parser suite."],
  ["withdraw", "/withdraw"],
  ["workflow", "/workflow"],
  ["worktree", "Received the delegated task update."],
];

for (const [name, content] of namedScenes) {
  for (const locale of ["en", "zh-CN"]) {
    test(`recorded scene ${name} opens in ${locale}`, async () => {
      const app = await open("./App.tsx", { width: 1200, height: 800, storage: { scene: "final", sceneName: name, locale } });
      if (["auth", "error", "rate-limit"].includes(name)) {
        await app.waitFor("id:worked");
        await app.press("id:worked");
      }
      await app.waitUntil(() => app.texts().some((line) => line.includes(content)), { timeout: 5000 });
      expect(app.texts()).toContain(locale === "en" ? "New Chat" : "新对话");
      if (name === "edit" || name === "commit" || name === "push") {
        const expected = name === "edit"
          ? (locale === "en" ? "main · 7 changed files" : "main · 7 个文件有改动")
          : (locale === "en" ? "main · Clean" : "main · 无改动");
        await app.waitUntil(() => app.texts().includes(expected), { timeout: 5000 });
      }
      if (name === "inbox-pending") {
        expect(app.shows("id:approval-dock")).toBe(true);
        expect(app.texts()).toContain("/inbox");
        await app.press("id:approval-once");
        await app.waitFor(locale === "en"
          ? "text:This build replays a recorded session, so it cannot send or change anything"
          : "text:当前版本只回放实录会话，不能发送或修改");
        expect(app.shows("id:approval-dock")).toBe(true);
      }
      if (name === "attach") {
        expect(app.texts().filter((line) => line.includes("notes.md")).length).toBeGreaterThan(1);
      }
    });
  }
}
