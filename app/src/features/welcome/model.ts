import type { AgentKind, AgentView, AuthView, InstallPhase, PermissionMode, ProjectCandidateView } from "../../store/types";
import { takesApiKey } from "../settings/providers/apiKey";
import type { SentenceCaption, SentenceLine, SentenceUnit } from "../../ui/Sentence";

export type AgentState = "ready" | "signin" | "old" | "unknown" | "checking" | "downloading" | "verifying" | "browser" | "terminal" | "updating" | "failed";

export type Ask = "wait" | "page" | "open" | "paste" | "code" | "key" | "checking";

export function askOf(auth: Pick<AuthView, "phase" | "interaction">, opened: boolean): Ask {
  if (auth.phase === "verifying") return "checking";
  const asked = auth.interaction;
  if (!asked) return "wait";
  if (asked.userCode) return "code";
  if (asked.field) return "key";
  if (asked.acceptsCallback) return "paste";
  return opened ? "page" : "open";
}

export const asksHere = (ask: Ask | null) => ask === "open" || ask === "paste" || ask === "code" || ask === "key";

export type Quiet = "wait" | "checking";
export const quiet = (ask: Ask): ask is Quiet => ask === "wait" || ask === "checking";

export type Flow = {
  install: InstallPhase | null;
  auth: Ask | null;
  terminal: boolean;
  failed: boolean;
  update: "running" | "failed" | null;
  checking: boolean;
  fresh: boolean;
};

export const idle: Flow = { install: null, auth: null, terminal: false, failed: false, update: null, checking: false, fresh: false };

export type Found = {
  id: string;
  kind: AgentKind;
  name: string;
  state: AgentState;
  ask: Ask | null;
  fresh: boolean;
  late: boolean;
  version: string | null;
};

export function onThisComputer(agent: AgentView): boolean {
  if (!agent.enabled || agent.status === "disabled") return false;
  const health = agent.health;
  if (!health) return agent.status === "ready" || agent.status === "unauthenticated";
  return health.state !== "disabled" && (health.installed || !!health.executable);
}

export function stillLooking(agent: AgentView): boolean {
  return agent.enabled && !agent.health && (agent.status === "checking" || agent.probePending);
}

export function agentState(agent: AgentView, flow: Flow): AgentState | null {
  if (flow.install) return flow.install === "verifying" || flow.install === "succeeded" ? "verifying" : "downloading";
  if (flow.auth) return "browser";
  if (flow.terminal) return "terminal";
  if (flow.update === "running") return "updating";
  if (!onThisComputer(agent)) return flow.fresh && flow.failed ? "failed" : null;
  const health = agent.health;
  if (!health) return agent.status === "unauthenticated" ? "signin" : "ready";
  if (health.message === "versionUnsupported") return "old";
  const unchecked = health.message === "shadowHomeInvalid" || health.message === "checkIncomplete";
  if (!health.installed || unchecked || health.state === "error") return agent.probePending || flow.checking ? "checking" : "unknown";
  if (health.authStatus === "unauthenticated") return "signin";
  return "ready";
}

export function found(agent: AgentView, flow: Flow): Found | null {
  const state = agentState(agent, flow);
  if (!state) return null;
  const late = (state === "signin" && flow.failed) || (state === "old" && flow.update === "failed");
  const ask = state === "browser" ? flow.auth : null;
  return { id: agent.agentId, kind: agent.kind, name: agent.name, state, ask, fresh: flow.fresh, late, version: agent.version ?? null };
}

export function ordered(agents: Found[], preferred: string | null): Found[] {
  const rank = (agent: Found) => {
    if (agent.state !== "ready") return isWorking(agent) ? 2 : 3;
    return agent.id === preferred ? 0 : 1;
  };
  return agents.map((agent, index) => ({ agent, index })).sort((a, b) => rank(a.agent) - rank(b.agent) || a.index - b.index).map((entry) => entry.agent);
}

const working: AgentState[] = ["browser", "terminal", "updating", "downloading", "verifying", "checking"];
export const isWorking = (agent: Found) => working.includes(agent.state);
export const usable = (agents: Found[]) => agents.filter((agent) => agent.state === "ready");
export const busyAgent = (agents: Found[]) => agents.find(isWorking);
export const troubled = (agents: Found[]) => busyAgent(agents) ?? agents.find((agent) => agent.state !== "ready");

export type MachineState = "online" | "adding" | "offline" | "pending" | "denied";
export type Machine = { id: string; name: string; state: MachineState; agents: { kind: AgentKind; name: string }[]; projects: number; detail: string };

export const near = (machines: Machine[]) => machines.filter((machine) => machine.state === "online" || machine.state === "adding");
export const linked = (machines: Machine[]) => machines.filter((machine) => machine.state !== "denied");
export const needsYou = (machines: Machine[]) =>
  machines.find((machine) => machine.state === "denied") ?? machines.find((machine) => machine.state === "pending");

export type Stage =
  | { kind: "offline"; stuck: boolean; busy: boolean }
  | { kind: "fix"; agent: Found }
  | { kind: "found" }
  | { kind: "looking" }
  | { kind: "none" };

export type Scene = {
  offline: boolean;
  retrying: boolean;
  stuck: boolean;
  looking: boolean;
  agents: Found[];
  machines: Machine[];
  installHere: boolean;
  history: "idle" | "reading" | "ok" | "failed";
  historyLate: boolean;
};

export function stageOf(scene: Scene): Stage {
  if (scene.offline) return { kind: "offline", stuck: scene.stuck, busy: scene.retrying };
  const problem = troubled(scene.agents);
  if (problem) return { kind: "fix", agent: problem };
  if (usable(scene.agents).length > 0) return { kind: "found" };
  return scene.looking ? { kind: "looking" } : { kind: "none" };
}

export function remoteFirst(scene: Scene): Machine | null {
  if (scene.agents.length > 0 || scene.looking || scene.offline || scene.installHere) return null;
  const hosts = near(scene.machines);
  return hosts.find((machine) => machine.state === "online" && machine.agents.length > 0) ?? hosts.find((machine) => machine.state === "adding") ?? null;
}

export function isFull(scene: Scene): boolean {
  if (remoteFirst(scene)) return true;
  const waiting = scene.history === "reading" && !scene.historyLate;
  return !scene.offline && usable(scene.agents).length > 0 && !waiting;
}

export const RECENT_DAYS = 30;
const DAY = 86_400_000;

export const chatsOf = (candidate: ProjectCandidateView) => candidate.recentThreadCount ?? candidate.threadCount;

export function recent(candidate: ProjectCandidateView, now: number): boolean {
  return !!candidate.git && chatsOf(candidate) >= 3 && now - candidate.lastActiveAt <= RECENT_DAYS * DAY;
}

export function shelves(candidates: ProjectCandidateView[], now: number): { main: ProjectCandidateView[]; rest: ProjectCandidateView[] } {
  const open = candidates.filter((candidate) => !candidate.alreadyImported);
  const byActivity = (a: ProjectCandidateView, b: ProjectCandidateView) => b.lastActiveAt - a.lastActiveAt;
  return {
    main: open.filter((candidate) => recent(candidate, now)).sort(byActivity),
    rest: open.filter((candidate) => !recent(candidate, now)).sort(byActivity),
  };
}

export type Phrases = {
  agents: string;
  and: string;
  comma: string;
  more: (rest: number) => string;
  bring: string;
  alone: string;
  later: string;
  start: string;
  connect: string;
  connectSeveral: string;
  mode: string;
  end: string;
  remote: [string, string, string];
  offline: string;
  stuck: string;
  reading: string;
  project: (name: string) => string;
  projects: (count: number) => string;
  noProjects: string;
  pickLater: string;
  computers: (count: number) => string;
  theirProjects: (count: number) => string;
  modes: Record<PermissionMode, string>;
  captions: Record<Exclude<AgentState, "ready" | "browser">, string>;
  asking: Record<Ask, string>;
};

export const slot = (name: string) => `\u27e6${name}\u27e7`;
const SLOT = /\u27e6(\w+)\u27e7/;
const JOINER = "\u00a0";

export function compose(template: string, prefix: string, slots: Record<string, SentenceUnit[]>): SentenceUnit[] {
  const units: SentenceUnit[] = [];
  let word = 0;
  for (const part of template.split(" ")) {
    if (!part) continue;
    const match = SLOT.exec(part);
    if (!match) {
      units.push({ key: `${prefix}${word}`, text: part });
      word += 1;
      continue;
    }
    const before = part.slice(0, match.index);
    const lead = before.endsWith(JOINER) ? before.slice(0, -1) : before;
    const tail = part.slice(match.index + match[0].length);
    const filled = slots[match[1] ?? ""] ?? [];
    filled.forEach((unit, index) => {
      units.push({
        ...unit,
        lead: index === 0 && lead ? lead : unit.lead,
        tail: index === filled.length - 1 && tail ? tail : unit.tail,
      });
    });
  }
  return units;
}

function inList(units: SentenceUnit[], phrases: Phrases): SentenceUnit[] {
  return units.map((unit, index) => {
    const last = index === units.length - 1;
    return {
      ...unit,
      lead: last && index > 0 ? phrases.and : unit.lead,
      tail: !last && index < units.length - 2 ? phrases.comma : unit.tail,
    };
  });
}

const ENDS = /[。？！.?!]$/;

export function inked(sentence: string, prefix: string, spaced: boolean): SentenceUnit[] {
  const end = ENDS.test(sentence) ? sentence.slice(-1) : "";
  const body = end ? sentence.slice(0, -1) : sentence;
  const words = spaced ? body.split(" ").filter(Boolean) : body.match(/[A-Za-z0-9]+|[^\sA-Za-z0-9]/g) ?? [];
  return words.map((text, index) => ({ key: `${prefix}${index}`, text: index === words.length - 1 ? text + end : text, ink: true }));
}

export function inkProgress(agent: Found): number {
  if (agent.state === "ready") return 1;
  if (agent.state === "updating") return 0.5;
  if (!agent.fresh) return 0;
  const steps: Record<AgentState, number> = {
    ready: 1, downloading: 0.38, failed: 0.38, verifying: 0.78, browser: 0.78, terminal: 0.78, signin: 0, checking: 0.78, old: 0, unknown: 0, updating: 0.5,
  };
  return steps[agent.state];
}

const captionGroup: Record<Exclude<AgentState, "ready">, string> = {
  signin: "signin", old: "old", unknown: "unknown", checking: "checking", downloading: "install", verifying: "install",
  browser: "browser", terminal: "terminal", updating: "updating", failed: "failed",
};

function captionOf(agent: Found, phrases: Phrases): SentenceCaption | undefined {
  if (agent.state === "ready") return undefined;
  return {
    key: captionGroup[agent.state],
    text: agent.state === "browser" ? phrases.asking[agent.ask ?? "wait"] : phrases.captions[agent.state],
    failed: agent.state === "failed",
    busy: agent.state === "browser" || agent.state === "checking" || agent.state === "terminal",
  };
}

function agentUnit(agent: Found, full: boolean, phrases: Phrases): SentenceUnit {
  return {
    key: `ag-${agent.id}`,
    text: agent.name,
    token: `agent:${agent.id}`,
    mark: { agent: agent.kind },
    usable: inkProgress(agent),
    coming: agent.state === "browser" || agent.state === "terminal",
    caption: full ? undefined : captionOf(agent, phrases),
  };
}

function machineUnit(machines: Machine[], phrases: Phrases): SentenceUnit {
  const first = machines[0];
  const on = machines.some((machine) => machine.state === "online");
  return {
    key: "tok-machines",
    text: machines.length === 1 && first ? first.name : phrases.computers(machines.length),
    token: "machines",
    mark: { icon: "cloud" },
    usable: on ? 1 : 0,
    coming: !on && machines.some((machine) => machine.state === "adding"),
  };
}

export type Draft = {
  scene: Scene;
  spaced: boolean;
  phrases: Phrases;
  chosen: string[];
  shelved: number;
  folder: string | null;
  mode: PermissionMode;
};

function withoutEnd(units: SentenceUnit[]): SentenceUnit[] {
  const last = units[units.length - 1];
  return last ? [...units.slice(0, -1), { ...last, tail: undefined }] : units;
}

function agentLine(draft: Draft, full: boolean): SentenceUnit[] {
  const { scene, phrases } = draft;
  const agents = scene.agents;
  if (agents.length === 0) {
    const blank: SentenceUnit[] = scene.looking ? [] : [{ key: "blank", text: "", blank: true }];
    return withoutEnd(compose(phrases.agents, "a", { agents: blank }));
  }
  const first = agents[0];
  const folded = agents.length > 2 && first !== undefined;
  const busy = busyAgent(agents);
  const unit = (agent: Found) => {
    const made = agentUnit(agent, full, phrases);
    return busy && busy !== agent ? { ...made, caption: undefined } : made;
  };
  const named = folded ? [unit(first)] : inList(agents.map(unit), phrases);
  const rest: SentenceUnit[] = folded ? [{ key: "tok-more", text: phrases.more(agents.length - 1), token: "more", usable: usable(agents).length > 0 ? 1 : 0 }] : [];
  const line = compose(phrases.agents, "a", { agents: [...named, ...rest] });
  return full ? line : withoutEnd(line);
}

function projectLine(draft: Draft): SentenceUnit[] {
  const { scene, phrases, chosen } = draft;
  const token = (text: string, busy = false): SentenceUnit[] => [{ key: "tok-projects", text, token: "projects", mark: busy ? { busy: true } : undefined }];
  if (scene.history === "reading") return compose(phrases.bring, "p", { projects: token(phrases.reading, true) });
  if (draft.shelved > 0) {
    const [only] = chosen;
    if (chosen.length === 1 && only !== undefined) return compose(phrases.bring, "p", { projects: token(phrases.project(only)) });
    if (chosen.length > 0) return compose(phrases.bring, "p", { projects: token(phrases.projects(chosen.length)) });
    return compose(phrases.alone, "n", { projects: token(phrases.noProjects) });
  }
  if (draft.folder) return compose(phrases.start, "f", { projects: token(draft.folder) });
  return compose(phrases.later, "l", { projects: token(phrases.pickLater) });
}

function remoteLines(machine: Machine, draft: Draft): SentenceLine[] {
  const { phrases } = draft;
  const first = compose(phrases.remote[0], "r", { machines: [machineUnit([machine], phrases)] });
  if (machine.state !== "online") return [{ key: "machines", units: withoutEnd(first) }];
  const lines: SentenceLine[] = [{ key: "machines", units: first }];
  if (machine.agents.length > 0) {
    const theirs = inList(machine.agents.map((agent): SentenceUnit => ({ key: `ra-${agent.kind}`, text: agent.name, ink: true, mark: { agent: agent.kind } })), phrases);
    lines.push({ key: "theirs", units: compose(phrases.remote[1], "s", { agents: theirs }) });
  }
  if (machine.projects > 0) {
    const count: SentenceUnit[] = [{ key: "qn", text: phrases.theirProjects(machine.projects), ink: true }];
    lines.push({ key: "pickup", units: compose(phrases.remote[2], "q", { projects: count }) });
  }
  const last = lines[lines.length - 1];
  const tail = last?.units[last.units.length - 1];
  if (last && tail) last.units = [...last.units.slice(0, -1), { ...tail, tail: phrases.end }];
  return lines;
}

export function sentence(draft: Draft): { lines: SentenceLine[]; full: boolean } {
  const { scene, phrases } = draft;
  const full = isFull(scene);
  if (scene.offline && !full) {
    const key = scene.stuck ? "os" : "o";
    return { lines: [{ key: "offline", units: inked(scene.stuck ? phrases.stuck : phrases.offline, key, draft.spaced) }], full };
  }
  const far = remoteFirst(scene);
  if (far) return { lines: remoteLines(far, draft), full };
  const lines: SentenceLine[] = [{ key: "agents", units: agentLine(draft, full) }];
  if (!full) return { lines, full };
  lines.push({ key: "projects", units: projectLine(draft) });
  const others = linked(scene.machines);
  if (others.length > 0) {
    const template = others.length === 1 ? phrases.connect : phrases.connectSeveral;
    lines.push({ key: "computers", units: compose(template, "c", { machines: [machineUnit(others, phrases)] }) });
  }
  lines.push({ key: "mode", units: compose(phrases.mode, "m", { mode: [{ key: "tok-mode", text: phrases.modes[draft.mode], token: "mode" }] }) });
  return { lines, full };
}

export type FixAction = "signIn" | "reinstall" | "update" | "recheck";

export function fixAction(agent: Found): FixAction | null {
  const actions: Partial<Record<AgentState, FixAction>> = { signin: "signIn", failed: "reinstall", old: "update", unknown: "recheck" };
  return actions[agent.state] ?? null;
}

export type FixLink = "apiKey" | "reopen" | "cancel" | "guide" | "another" | "command" | "locate";

export function fixLinks(agent: Found): FixLink[] {
  if (agent.state === "browser") return agent.ask === "page" ? ["reopen", "cancel"] : ["cancel"];
  if (agent.state === "terminal") return ["cancel"];
  if (agent.state === "failed") return ["guide", "another"];
  if (agent.state === "downloading" || agent.state === "verifying") return ["command", "cancel"];
  if (agent.state === "old") return ["guide"];
  if (agent.state === "unknown") return ["locate"];
  return [];
}

export type Running = "signIn" | "install" | "update" | "recheck";

export function runningAction(agent: Found): Running {
  const actions: Partial<Record<AgentState, Running>> = { browser: "signIn", terminal: "signIn", updating: "update", checking: "recheck" };
  return actions[agent.state] ?? "install";
}

export type Key =
  | { kind: "enter"; live: boolean }
  | { kind: "retry"; busy: boolean }
  | { kind: "fix"; action: FixAction; agent: Found }
  | { kind: "running"; action: Running; agent: Found }
  | { kind: "joining"; machine: Machine }
  | { kind: "looking" }
  | null;

export type Acts = {
  key: Key;
  links: ({ kind: "fix"; action: FixAction; agent: Found } | { kind: "link"; link: FixLink; agent: Found } | { kind: "reread" } | { kind: "installHere" } | { kind: "useRemote"; machine: Machine } | { kind: "diagnose" } | { kind: "others" } | { kind: "locate" })[];
};

export function actsOf(scene: Scene, writing: boolean): Acts {
  const stage = stageOf(scene);
  const full = isFull(scene);
  const far = remoteFirst(scene);
  const linksOf = (agent: Found): Acts["links"] => fixLinks(agent).map((link) => ({ kind: "link", link, agent }));
  if (full) {
    if (far && far.state !== "online") return { key: { kind: "joining", machine: far }, links: [{ kind: "installHere" }] };
    const key: Key = { kind: "enter", live: !writing };
    if (far) return { key, links: [{ kind: "installHere" }] };
    if (stage.kind === "fix") {
      const action = isWorking(stage.agent) ? null : fixAction(stage.agent);
      return { key, links: [...(action ? [{ kind: "fix" as const, action, agent: stage.agent }] : []), ...linksOf(stage.agent)] };
    }
    return { key, links: scene.history === "failed" ? [{ kind: "reread" }] : [] };
  }
  if (stage.kind === "offline") return { key: { kind: "retry", busy: stage.busy }, links: stage.stuck ? [{ kind: "diagnose" }] : [] };
  if (stage.kind === "fix") {
    if (isWorking(stage.agent)) return { key: { kind: "running", action: runningAction(stage.agent), agent: stage.agent }, links: linksOf(stage.agent) };
    const action = fixAction(stage.agent);
    const keyed = action === "signIn" && takesApiKey(stage.agent.kind);
    return {
      key: action ? { kind: "fix", action, agent: stage.agent } : null,
      links: [...(keyed ? [{ kind: "link" as const, link: "apiKey" as const, agent: stage.agent }] : []), ...linksOf(stage.agent)],
    };
  }
  if (stage.kind !== "none") return { key: { kind: "looking" }, links: [] };
  const from = scene.installHere ? near(scene.machines)[0] : undefined;
  return { key: null, links: [...(from ? [{ kind: "useRemote" as const, machine: from }] : []), { kind: "others" }, { kind: "locate" }] };
}

export type Note =
  | { code: "historyReading" }
  | { code: "historyFailed" }
  | { code: "folderPicked"; name: string }
  | { code: "folderEmpty" }
  | { code: "projectsNone" }
  | { code: "projects"; count: number; chats: number; names: string[]; more: boolean }
  | { code: "mode"; mode: PermissionMode }
  | { code: "skip" }
  | { code: "more"; names: string[]; first: string }
  | { code: "agentReady"; agent: Found }
  | { code: "fix"; agent: Found }
  | { code: "machine"; machine: Machine }
  | { code: "machines"; online: number; offline: number }
  | { code: "offline"; stuck: boolean; busy: boolean }
  | { code: "looking" }
  | { code: "none" }
  | { code: "away"; machine: Machine }
  | { code: "remoteFirst"; machine: Machine }
  | { code: "stillLooking" };

export type NoteInput = {
  scene: Scene;
  rest: string | null;
  slow: boolean;
  chosen: { name: string; chats: number }[];
  shelved: number;
  folder: string | null;
  mode: PermissionMode;
};

function restNote(input: NoteInput, full: boolean): Note | null {
  const { scene, rest } = input;
  if (!rest) return null;
  if (full && rest === "projects") {
    if (scene.history === "reading") return { code: "historyReading" };
    if (scene.history === "failed") return { code: "historyFailed" };
    if (input.shelved === 0) return input.folder ? { code: "folderPicked", name: input.folder } : { code: "folderEmpty" };
    if (input.chosen.length === 0) return { code: "projectsNone" };
    return {
      code: "projects",
      count: input.chosen.length,
      chats: input.chosen.reduce((sum, project) => sum + project.chats, 0),
      names: input.chosen.slice(0, 3).map((project) => project.name),
      more: input.chosen.length > 3,
    };
  }
  if (full && rest === "mode") return { code: "mode", mode: input.mode };
  if (rest === "skip") return { code: "skip" };
  const ready = usable(scene.agents);
  const [first] = ready;
  if (rest === "more" && first) return { code: "more", names: scene.agents.map((agent) => agent.name), first: first.name };
  if (rest.startsWith("agent:")) {
    const agent = scene.agents.find((candidate) => candidate.id === rest.slice(6));
    if (agent) return agent.state === "ready" ? { code: "agentReady", agent } : fixNote(agent);
  }
  if (rest === "machines" && scene.machines.length > 0) {
    const others = linked(scene.machines);
    const hot = needsYou(scene.machines);
    const [only] = others;
    if (hot) return { code: "machine", machine: hot };
    if (others.length === 1 && only) return { code: "machine", machine: only };
    if (others.length > 0) return { code: "machines", online: scene.machines.filter((machine) => machine.state === "online").length, offline: others.length - near(scene.machines).length };
  }
  return null;
}

const saysMore: Record<AgentState, (agent: Found) => boolean> = {
  ready: () => false,
  signin: (agent) => agent.late,
  old: (agent) => agent.late || agent.version !== null,
  unknown: () => true,
  checking: () => false,
  downloading: () => true,
  verifying: () => true,
  browser: (agent) => !quiet(agent.ask ?? "wait"),
  terminal: () => true,
  updating: () => false,
  failed: () => true,
};

function fixNote(agent: Found): Note | null {
  return saysMore[agent.state](agent) ? { code: "fix", agent } : null;
}

export function noteOf(input: NoteInput): Note | null {
  const { scene } = input;
  const full = isFull(scene);
  const resting = restNote(input, full);
  if (resting) return resting;
  const stage = stageOf(scene);
  const others = linked(scene.machines);
  if (!full) {
    if (stage.kind === "offline") return { code: "offline", stuck: stage.stuck, busy: stage.busy };
    if (stage.kind === "fix") return fixNote(stage.agent);
    if (stage.kind !== "none") return { code: "looking" };
    const waiting = others.find((machine) => machine.state === "pending") ?? others.find((machine) => machine.state === "offline");
    if (!waiting || scene.installHere) return { code: "none" };
    return waiting.state === "pending" ? { code: "machine", machine: waiting } : { code: "away", machine: waiting };
  }
  const far = remoteFirst(scene);
  if (far) return far.state === "online" ? { code: "remoteFirst", machine: far } : null;
  const fix = stage.kind === "fix" ? fixNote(stage.agent) : null;
  if (fix) return fix;
  if (scene.history === "failed") return { code: "historyFailed" };
  const hot = needsYou(scene.machines);
  if (hot) return { code: "machine", machine: hot };
  if (scene.looking && input.slow) return { code: "stillLooking" };
  if (scene.history === "reading") return { code: "historyReading" };
  const [firstOther] = others;
  if (firstOther && near(scene.machines).length === 0) return { code: "machine", machine: firstOther };
  return null;
}
