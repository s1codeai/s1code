export type MentionAgent = {
  agentId: string;
  name: string;
  kind: string;
  enabled: boolean;
  models: { modelId: string; name: string; hidden: boolean }[];
};

export type MentionThread = { threadId: string; title: string };

export type Suggestion =
  | { kind: "model"; key: string; label: string; detail: string; agentKind: string; token: string }
  | { kind: "thread"; key: string; label: string; detail: string; token: string };

const MODEL_LIMIT = 8;
const THREAD_LIMIT = 5;

function terms(query: string): string[] {
  return query
    .toLowerCase()
    .split(/[\s:/-]+/)
    .filter((term) => term.length > 0);
}

function words(text: string): string[] {
  return text
    .toLowerCase()
    .split(/[^\p{L}\p{N}.]+/u)
    .filter((word) => word.length > 0);
}

export function modelSuggestions(agents: MentionAgent[], query: string): Suggestion[] {
  const wanted = terms(query);
  if (wanted.join("").length < 2) return [];
  const out: Suggestion[] = [];
  for (const agent of agents) {
    if (!agent.enabled || agent.kind === "fake") continue;
    for (const model of agent.models) {
      if (model.hidden) continue;
      const haystack = [model.name, model.modelId, agent.kind, agent.name, agent.agentId].flatMap(words);
      const matches = wanted.every((term) => haystack.some((word) => word.startsWith(term)));
      if (!matches) continue;
      out.push({
        kind: "model",
        key: `model:${agent.agentId}/${model.modelId}`,
        label: model.name || model.modelId,
        detail: agent.name,
        agentKind: agent.kind,
        token: `model:${agent.agentId}/${model.modelId}`,
      });
      if (out.length >= MODEL_LIMIT) return out;
    }
  }
  return out;
}

function contextLabel(title: string): string {
  return title
    .replace(/[[\]\\\r\n]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function threadSuggestions(threads: MentionThread[], query: string, current?: string): Suggestion[] {
  const needle = query.trim().toLowerCase();
  if (needle.length === 0) return [];
  return threads
    .filter((thread) => thread.threadId !== current && thread.title.toLowerCase().includes(needle))
    .slice(0, THREAD_LIMIT)
    .map((thread) => ({
      kind: "thread" as const,
      key: `thread:${thread.threadId}`,
      label: thread.title,
      detail: thread.threadId,
      token: `[${contextLabel(thread.title)}](s1-context://v1/thread/${thread.threadId})`,
    }));
}

const LOGO_COLORS: Record<string, string> = { claude: "#d97757" };

export function logoColor(agentKind: string): string | null {
  return LOGO_COLORS[agentKind] ?? null;
}
