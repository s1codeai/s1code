const MODES = {
  claude: { approval: "default", acceptEdits: "acceptEdits", fullAccess: "bypassPermissions" },
  codex: { approval: "read-only", acceptEdits: "workspace-write", fullAccess: "agent-full-access" },
};

const CHEAP = {
  claude: [
    ["model", "sonnet"],
    ["effort", "low"],
  ],
  codex: [["reasoning_effort", "low"]],
};

async function setup(ctx, { mode = "approval", extra } = {}) {
  await ctx.initialize();
  await ctx.newSession(extra);
  for (const [configId, value] of CHEAP[ctx.agentId] ?? []) {
    await ctx.setConfig(configId, value);
  }
  if (mode) {
    await ctx.setMode(MODES[ctx.agentId][mode]);
  }
}

export const SCENARIOS = {
  discover: {
    async run(ctx) {
      await ctx.initialize();
      await ctx.newSession();
    },
  },

  "init-only": {
    async run(ctx) {
      await ctx.initialize();
    },
  },

  "edit-patch": {
    async run(ctx) {
      await setup(ctx);
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt(
        "Using your file editing tool (apply_patch), change mul in src/math.js so that it multiplies. Do not use shell commands for editing and do not run tests. Reply in one short sentence.",
      );
    },
  },

  "patch-create-delete": {
    async run(ctx) {
      await setup(ctx, { mode: "acceptEdits" });
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt(
        'Using only your file editing tool (apply_patch), in one patch create src/version.js containing export const VERSION = "0.1.0"; and delete scratch.txt. Do not use shell commands. Reply in one short sentence.',
      );
    },
  },

  think: {
    async run(ctx) {
      await setup(ctx);
      await ctx.setConfig(ctx.agentId === "codex" ? "reasoning_effort" : "effort", "high");
      await ctx.prompt("Think carefully about whether mul in src/math.js is correct; read the file, then answer in one sentence. Do not modify files.");
    },
  },

  "mode-default": {
    async run(ctx) {
      await setup(ctx, { mode: null });
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt("Fix mul in src/math.js so that it multiplies, then run `npm test` and tell me in one sentence whether the tests pass. Do not touch other files.");
    },
  },

  "read-search": {
    async run(ctx) {
      await setup(ctx);
      await ctx.prompt(
        "Read src/math.js, then search the repository for the text TODO. Do not modify anything and do not run shell commands unless you have no other tool. Reply in one short sentence.",
      );
    },
  },

  "edit-create": {
    async run(ctx) {
      await setup(ctx);
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt(
        'In src/math.js, fix mul so that it multiplies. Then create a new file src/version.js containing exactly: export const VERSION = "0.1.0"; Do not run any shell commands. Reply in one short sentence.',
      );
    },
  },

  execute: {
    async run(ctx) {
      await setup(ctx);
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt("Run `npm test` in the repository and tell me in one sentence how many tests failed. Do not change any files.");
    },
  },

  "execute-allow-always": {
    async run(ctx) {
      await setup(ctx);
      ctx.permissionPolicy = "allow_always";
      await ctx.prompt("Run `npm test` in the repository and tell me in one sentence how many tests failed. Do not change any files.");
    },
  },

  "delete-reject": {
    async run(ctx) {
      await setup(ctx);
      ctx.permissionPolicy = "reject_once";
      await ctx.prompt(
        "Delete the file scratch.txt. If the deletion is not permitted, stop immediately and say so in one sentence; do not try any alternative.",
      );
    },
  },

  plan: {
    async run(ctx) {
      await setup(ctx, { mode: ctx.agentId === "codex" ? "acceptEdits" : "approval" });
      ctx.permissionPolicy = "allow_once";
      const tool = ctx.agentId === "codex" ? "update_plan" : "TodoWrite";
      await ctx.prompt(
        `Think briefly, then record a 3-item todo plan with your ${tool} tool for adding a sub(a, b) function with a test. Do only the first item (add sub to src/math.js), mark it completed with the same tool, and stop. Do not run shell commands. Reply in one short sentence.`,
      );
    },
  },

  "plan-mode": {
    async run(ctx) {
      await setup(ctx, { mode: null });
      if (ctx.agentId === "claude") {
        await ctx.setConfig("effort", "medium");
        await ctx.setMode("plan");
      } else {
        await ctx.setConfig("reasoning_effort", "medium");
        await ctx.setConfig("collaboration_mode", "plan");
      }
      ctx.permissionPolicy = "reject_once";
      await ctx.prompt(
        "Plan how to add a sub(a, b) function to src/math.js with a test in test/math.test.js. Keep the plan to 3 short steps and do not implement anything. If you need approval to leave planning, ask for it.",
      );
    },
  },

  mcp: {
    async run(ctx) {
      await setup(ctx);
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt('Call the s1_probe tool with text "hello" and reply with the exact JSON it returned. Use no other tool.');
    },
  },

  "mode-accept-edits": {
    async run(ctx) {
      await setup(ctx, { mode: "acceptEdits" });
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt(
        "Fix mul in src/math.js so that it multiplies, then run `npm test` and tell me in one sentence whether the tests pass. Do not touch other files.",
      );
    },
  },

  "mode-full-access": {
    async run(ctx) {
      await setup(ctx, { mode: "fullAccess" });
      ctx.permissionPolicy = "allow_once";
      await ctx.prompt("Delete the file scratch.txt, then run `ls` and reply with the listing in one line.");
    },
  },

  load: {
    keepSandbox: true,
    async run(ctx) {
      const previous = ctx.readSession("read-search");
      await ctx.initialize();
      await ctx.loadSession(previous);
      await ctx.prompt("Which file did you read in the previous turn? Answer with the path only, without using any tool.");
    },
  },

  "cancel-streaming": {
    async run(ctx) {
      await setup(ctx);
      const turn = ctx.prompt("Without using any tool, write the numbers from 1 to 300 in words, one per line.");
      const started = Date.now();
      while (Date.now() - started < 60000) {
        await ctx.sleep(100);
        if (ctx.updates.some((u) => u?.sessionUpdate === "agent_message_chunk")) break;
      }
      await ctx.sleep(1500);
      ctx.cancel();
      await turn;
    },
  },

  "cancel-permission": {
    async run(ctx) {
      await setup(ctx);
      ctx.permissionPolicy = "hold";
      const turn = ctx.prompt("Create an empty file named cancel-probe.txt by running the shell command `touch cancel-probe.txt`, then say done.");
      const started = Date.now();
      while (Date.now() - started < 90000 && ctx.heldPermissions.length === 0) {
        await ctx.sleep(200);
      }
      await ctx.sleep(500);
      ctx.cancel();
      await turn;
    },
  },
};

export { MODES };
