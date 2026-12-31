import { expect, type Page } from "@playwright/test";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;

type Params = { bucket_starts: number[]; history_starts: number[] };

const logs = [
  { agent: "claude", models: [["claude-opus-5-5", 0.5, 0.75], ["claude-sonnet-5-5", 0.25, 0.125]] },
  { agent: "codex", models: [["gpt-6.2", 0.25, 0.125]] },
] as const;

function usageReport({ bucket_starts, history_starts }: Params, amount: number) {
  if (amount === 0) return { sources: { read_at: Date.now(), logs: [] } };
  const weights = bucket_starts.map((_, index) => 1 + (index % 3));
  const whole = weights.reduce((sum, weight) => sum + weight, 0);
  const today = history_starts[history_starts.length - 1];
  return {
    sources: {
      read_at: Date.now(),
      logs: logs.map(({ agent, models }, log) => ({
        id: agent,
        path: `/logs/${agent}`,
        agent_id: agent,
        status: "ok",
        session_ids: [`${agent}-session`],
        buckets: bucket_starts.flatMap((start, index) => models.map(([model_id, tokens, cost]) => {
          const part = amount * weights[index] / whole;
          return {
            agent_id: agent, model_id, hour: Math.floor(start / HOUR), start, turns: 10, priced_turns: 10,
            input_tokens: Math.round(part * tokens * 1e6), output_tokens: 0, cost_nanos: Math.round(part * cost * 1e9),
            stream_ms: 0, stream_tokens: 0,
          };
        })),
        history: log > 0 ? [] : [{
          day: Math.floor((today + DAY / 2) / DAY), start: today, tokens: amount * 1e6, turns: 10, priced_turns: 10, cost_nanos: amount * 1e9,
        }],
      })),
    },
  };
}

export async function holdUsage(page: Page) {
  const reads: { answer: (amount: number) => void }[] = [];
  let answered = 0;
  let limitChecks = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const request = JSON.parse(String(data));
      if (request.op === "agent.refresh") limitChecks += 1;
      if (request.op !== "usage.summary") return server.send(data);
      reads.push({
        answer: (amount) => route.send(JSON.stringify({ id: request.id, ok: true, result: usageReport(request.params, amount) })),
      });
    });
  });
  return {
    reads: () => reads.length,
    limitChecks: () => limitChecks,
    async next() {
      await expect.poll(() => reads.length).toBeGreaterThan(answered);
      return reads[answered++];
    },
  };
}
