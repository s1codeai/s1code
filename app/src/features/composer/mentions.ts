import type { MoveView } from "../../store/types";
import { matchesMachine } from "../../shared/machineSearch";
import type { ProjectItemRecord } from "../workstream/items";
import { threadToken } from "./richDraft";
import { defaultVariant, modelChoices } from "./modelChoices";

export type MentionAgent = {
  agentId: string;
  name: string;
  kind: string;
  enabled: boolean;
  models: { modelId: string; name: string; hidden: boolean; more?: boolean; efforts?: string[]; isDefault?: boolean }[];
};

type MentionThread = { threadId: string; title: string; envId: string; handoff?: Pick<MoveView, "phase"> | null };

export type ProjectPart = "post" | "chat" | "memory" | "watch" | "routine" | "shelf" | "task";
type Suggested = { key: string; label: string; detail: string; token: string };

export type Suggestion = Suggested & (
  | { kind: "model"; agentKind: string }
  | { kind: "thread"; group?: "chat" }
  | { kind: "machine" | "file" | "skill" }
  | { kind: "command"; run?: () => void }
  | { kind: "part"; part: ProjectPart }
  | { kind: "item"; group: ProjectPart; record: ProjectItemRecord }
  | { kind: "start"; group: ProjectPart | "brief"; text: string }
  | { kind: "attach"; images: boolean; run: () => void }
);

export const sideCommands = ["/side", "/btw", "/sidechat"] as const;

export function sideQuestion(text: string): string | null {
  const trimmed = text.trim();
  const command = trimmed.split(/\s/, 1)[0]?.toLowerCase();
  return command && sideCommands.some(token => token === command) ? trimmed.slice(command.length).trim() : null;
}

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
  if (query && wanted.join("").length < 2) return [];
  const out: Suggestion[] = [];
  for (const agent of agents) {
    if (!agent.enabled) continue;
    const agentWords = words(`${agent.name} ${agent.kind} ${agent.agentId}`);
    const visible = agent.models.filter((model) => !model.hidden && (wanted.length > 0 || !model.more));
    for (const choice of modelChoices(visible)) {
      const model = { ...choice, modelId: defaultVariant(choice) };
      const haystack = words(model.name === model.modelId ? model.name : `${model.name} ${model.modelId}`).concat(agentWords);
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

export function contextLabel(title: string): string {
  return title
    .replace(/[[\]\\\r\n]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

type Host = { envId: string; label: string; advertisedLabel?: string };

export function machineSuggestions(machines: Host[], linked: ReadonlyMap<string, string>, query: string, describe: (linked: boolean) => string): Suggestion[] {
  const all = new Map(machines.map((host) => [host.envId, host]));
  for (const [envId, label] of linked) if (!all.has(envId)) all.set(envId, { envId, label });
  const matches: Suggestion[] = [];
  const usableFirst = [...all].sort(([a], [b]) => Number(linked.has(b)) - Number(linked.has(a)));
  for (const [id, host] of usableFirst) {
    if (!matchesMachine(query, host.label, host.advertisedLabel, linked.get(id))) continue;
    const label = contextLabel(host.label).slice(0, 512);
    matches.push({
      kind: "machine", key: `machine:${id}`, label, detail: describe(linked.has(id)),
      token: `[${label}](s1-context://v1/environment/${id})`,
    });
    if (matches.length >= THREAD_LIMIT) break;
  }
  return matches;
}

export function threadSuggestions<T extends MentionThread>(
  threads: T[], envId: string, query: string, workspace: (thread: T) => string | undefined, current?: string,
  linked?: ReadonlyMap<string, string>, localId?: string | null,
): Suggestion[] {
  const needle = query.trim().toLowerCase();
  const out: Suggestion[] = [];
  for (const thread of threads) {
    if (thread.handoff?.phase === "moved") continue;
    const here = thread.envId === envId;
    const remote = thread.envId === "local" ? localId : thread.envId;
    if (!here && (!remote || !linked?.has(remote))) continue;
    if ((here && thread.threadId === current) || (needle && !thread.title.toLowerCase().includes(needle))) continue;
    const key = here ? thread.threadId : `${remote}_${thread.threadId}`;
    out.push({
      kind: "thread",
      key: `thread:${key}`,
      label: thread.title,
      detail: [!here && remote && linked?.get(remote), workspace(thread)].filter(Boolean).join(" · "),
      token: threadToken(contextLabel(thread.title), key),
    });
    if (out.length >= THREAD_LIMIT) break;
  }
  return out;
}

export function pathSuggestion(path: string): Suggestion {
  const label = path.split("/").at(-1) ?? path;
  const escaped = label.replace(/[\\[\]]/g, (char) => "\\" + char);
  const href = path.split("/").map((part) => encodeURIComponent(part).replaceAll("(", "%28").replaceAll(")", "%29")).join("/");
  return { kind: "file", key: path, label, detail: path, token: `[${escaped}](./${href})` };
}

export function pathMayMatch(query: string, path: string): boolean {
  const text = path.toLowerCase();
  let from = 0;
  for (const char of query.trim().toLowerCase()) {
    const at = text.indexOf(char, from);
    if (at < 0) return false;
    from = at + char.length;
  }
  return true;
}

export type BuiltinCommand = { name: string; detail: string; token: string; atStartOnly?: boolean; run?: () => void };
export type CatalogCommand = { name: string; description?: string | null; hint?: string | null };
export type CatalogSkill = { name: string; description?: string | null; invoke: string };
export type SlashInput = {
  query: string;
  atStart: boolean;
  builtins: BuiltinCommand[];
  commands: CatalogCommand[];
  skills: CatalogSkill[];
};

const FUZZY = 100;

function nameScore(name: string, query: string): number | null {
  const text = name.toLowerCase();
  if (!query || text === query) return 0;
  if (text.startsWith(query)) return 2;
  if (text.split(/[-_/:]/).slice(1).some((part) => part.startsWith(query))) return 4;
  if (text.includes(query)) return 6;
  let from = 0;
  let last = -1;
  let gaps = 0;
  for (const char of query) {
    const at = text.indexOf(char, from);
    if (at < 0) return null;
    if (last >= 0) gaps += at - last - 1;
    last = at;
    from = at + 1;
  }
  return FUZZY + gaps;
}

function descriptionScore(description: string | null | undefined, query: string): number | null {
  const text = description?.toLowerCase() ?? "";
  if (!query || !text) return null;
  if (text === query) return 20;
  if (text.startsWith(query)) return 22;
  if (text.split(/[\s\-_/]+/).some((word) => word.startsWith(query))) return 24;
  if (text.includes(query)) return 26;
  return null;
}

export function rank(name: string, description: string | null | undefined, query: string): number | null {
  const byName = nameScore(name, query);
  if (byName !== null && byName < FUZZY) return byName;
  return descriptionScore(description, query) ?? byName;
}

type Ranked = { score: number; origin: number; name: string; suggestion: Suggestion };

function ordered(entries: Ranked[]): Suggestion[] {
  return entries
    .sort((a, b) => a.score - b.score || a.origin - b.origin || a.name.localeCompare(b.name))
    .map((entry) => entry.suggestion);
}

export function slashSuggestions(input: SlashInput): Suggestion[] {
  const query = input.query.trim().toLowerCase().replace(/^\//, "");
  const skills = new Set(input.skills.map((skill) => skill.name.toLowerCase()));
  const builtins = input.builtins.filter((command) => input.atStart || !command.atStartOnly);
  const taken = new Set(builtins.map((command) => command.name.toLowerCase()));
  const commands: Ranked[] = [];
  for (const command of builtins) {
    const score = rank(command.name, command.detail, query);
    if (score === null) continue;
    commands.push({
      score,
      origin: 0,
      name: command.name,
      suggestion: { kind: "command", key: "command-" + command.name, label: "/" + command.name, detail: command.detail, token: command.token, run: command.run },
    });
  }
  if (input.atStart) {
    for (const command of input.commands) {
      const name = command.name.toLowerCase();
      if (taken.has(name) || skills.has(name)) continue;
      taken.add(name);
      const detail = command.description || command.hint || "";
      const score = rank(command.name, detail, query);
      if (score === null) continue;
      commands.push({
        score,
        origin: 1,
        name: command.name,
        suggestion: { kind: "command", key: "provider-" + command.name, label: "/" + command.name, detail, token: "/" + command.name },
      });
    }
  }
  const found: Ranked[] = [];
  for (const skill of input.skills) {
    const score = rank(skill.name, skill.description, query);
    if (score === null) continue;
    found.push({
      score,
      origin: 2,
      name: skill.name,
      suggestion: { kind: "skill", key: "skill-" + skill.name, label: skill.name, detail: skill.description ?? "", token: skill.invoke },
    });
  }
  return [...ordered(commands), ...ordered(found)];
}
