import { locale } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, joinParts, tn } from "../../i18n/format";
import type { PermissionMode } from "../../store/types";
import { permissionHint, permissionLabel } from "../composer/permission";
import { quiet, slot, type AgentState, type Ask, type FixAction, type FixLink, type Found, type Machine, type Phrases, type Quiet, type Running } from "./model";

export const spaced = () => !locale().startsWith("zh");

const modes: Record<PermissionMode, () => string> = {
  approvalRequired: () => t("welcome.token.mode.ask"),
  autoAcceptEdits: () => t("welcome.token.mode.edit"),
  auto: () => t("welcome.token.mode.auto"),
  fullAccess: () => t("welcome.token.mode.full"),
};

export const stateWords: Record<AgentState, () => string> = {
  ready: () => t("welcome.state.ready"),
  signin: () => t("welcome.state.signIn"),
  old: () => t("welcome.state.old"),
  unknown: () => t("welcome.state.unknown"),
  checking: () => t("welcome.state.checking"),
  downloading: () => t("welcome.state.downloading"),
  verifying: () => t("welcome.state.verifying"),
  browser: () => t("welcome.state.browser"),
  terminal: () => t("welcome.state.terminal"),
  updating: () => t("welcome.state.updating"),
  failed: () => t("welcome.state.failed"),
};

const asking: Record<Ask, () => string> = {
  wait: () => t("welcome.auth.starting"),
  page: stateWords.browser,
  open: stateWords.browser,
  paste: stateWords.browser,
  code: stateWords.browser,
  checking: () => t("welcome.auth.verifying"),
};

export const statusOf = (agent: Found) => (agent.state === "browser" ? asking[agent.ask ?? "wait"]() : stateWords[agent.state]());

export function phrases(): Phrases {
  return {
    agents: t("welcome.sentence.agents", { agents: slot("agents") }),
    and: t("welcome.sentence.and"),
    comma: t("welcome.sentence.comma"),
    more: (rest) => tn("welcome.sentence.more", rest),
    bring: t("welcome.sentence.bring", { projects: slot("projects") }),
    alone: t("welcome.sentence.alone", { projects: slot("projects") }),
    later: t("welcome.sentence.later", { projects: slot("projects") }),
    start: t("welcome.sentence.start", { projects: slot("projects") }),
    connect: t("welcome.sentence.connect", { machines: slot("machines") }),
    connectSeveral: t("welcome.sentence.connectSeveral", { machines: slot("machines") }),
    mode: t("welcome.sentence.mode", { mode: slot("mode") }),
    end: t("welcome.sentence.end"),
    remote: [
      t("welcome.sentence.remote.connect", { machines: slot("machines") }),
      t("welcome.sentence.remote.use", { agents: slot("agents") }),
      t("welcome.sentence.remote.pickUp", { projects: slot("projects") }),
    ],
    offline: t("welcome.sentence.offline"),
    stuck: t("welcome.sentence.stuck"),
    reading: t("welcome.token.reading"),
    project: (name) => t("welcome.token.project", { name }),
    projects: (count) => tn("welcome.token.projects", count),
    noProjects: t("welcome.token.noProjects"),
    pickLater: t("welcome.token.pickLater"),
    computers: (count) => tn("welcome.token.computers", count),
    theirProjects: (count) => tn("welcome.token.theirProjects", count),
    modes: {
      approvalRequired: modes.approvalRequired(),
      autoAcceptEdits: modes.autoAcceptEdits(),
      auto: modes.auto(),
      fullAccess: modes.fullAccess(),
    },
    captions: {
      signin: stateWords.signin(),
      old: stateWords.old(),
      unknown: stateWords.unknown(),
      checking: stateWords.checking(),
      downloading: stateWords.downloading(),
      verifying: stateWords.verifying(),
      terminal: stateWords.terminal(),
      updating: stateWords.updating(),
      failed: stateWords.failed(),
    },
    asking: {
      wait: asking.wait(),
      page: asking.page(),
      open: asking.open(),
      paste: asking.paste(),
      code: asking.code(),
      checking: asking.checking(),
    },
  };
}

export const fixLabels: Record<FixAction, (name: string) => string> = {
  signIn: (name) => t("welcome.act.signIn", { name }),
  reinstall: (name) => t("welcome.act.reinstall", { name }),
  update: (name) => t("welcome.act.update", { name }),
  recheck: (name) => t("welcome.act.recheck", { name }),
};

export const runningLabels: Record<Running, (name: string) => string> = {
  signIn: (name) => t("welcome.act.signIn", { name }),
  install: (name) => t("welcome.act.install", { name }),
  update: (name) => t("welcome.act.update", { name }),
  recheck: (name) => t("welcome.act.recheck", { name }),
};

export const shortFix: Record<FixAction, () => string> = {
  signIn: () => t("welcome.agent.signInAction"),
  reinstall: () => t("welcome.retry"),
  update: () => t("updates.confirm"),
  recheck: () => t("welcome.pop.recheck"),
};

export const linkLabels: Record<FixLink, () => string> = {
  reopen: () => t("welcome.link.reopen"),
  cancel: () => t("common.cancel"),
  guide: () => t("settings.provider.installGuide"),
  another: () => t("welcome.link.another"),
  command: () => t("welcome.link.command"),
  locate: () => t("welcome.link.locate"),
};

export type Said = { head?: string; text: string };

const steps: Record<Exclude<Ask, Quiet>, () => string> = {
  page: () => t("welcome.fix.browserSub"),
  open: () => t("welcome.fix.openSub"),
  paste: () => t("welcome.fix.pasteSub"),
  code: () => t("welcome.fix.codeSub"),
};

export function trouble(agent: Found, failure: string | null): Said {
  const name = agent.name;
  const says: Record<AgentState, () => Said> = {
    ready: () => ({ head: name, text: t("welcome.note.foundPlain") }),
    signin: () => agent.late
      ? { head: t("welcome.fix.timeout", { name }), text: failure ?? t("welcome.fix.timeoutSub") }
      : { head: t("welcome.fix.signIn", { name }), text: t("welcome.fix.signInSub") },
    browser: () => {
      const ask = agent.ask ?? "wait";
      return quiet(ask) ? { text: asking[ask]() } : { head: t("welcome.fix.browser", { name }), text: steps[ask]() };
    },
    terminal: () => ({ head: t("welcome.fix.terminal", { name }), text: t("welcome.fix.terminalSub") }),
    downloading: () => ({ head: t("welcome.fix.installing", { name }), text: t("welcome.fix.installingSub") }),
    verifying: () => ({ head: t("welcome.fix.installing", { name }), text: t("welcome.fix.installingSub") }),
    failed: () => ({ head: t("welcome.fix.failed", { name }), text: failure ?? t("welcome.fix.failedSub") }),
    old: () => agent.late
      ? { head: t("welcome.fix.updateFailed", { name }), text: failure ?? t("welcome.fix.updateFailedSub") }
      : { head: t("welcome.fix.old", { name }), text: agent.version ? t("welcome.fix.oldSub", { version: agent.version }) : t("welcome.fix.oldSubPlain") },
    updating: () => ({ head: t("welcome.fix.old", { name }), text: t("welcome.fix.updatingSub") }),
    unknown: () => ({ head: t("welcome.fix.unknown", { name }), text: t("welcome.fix.unknownSub") }),
    checking: () => ({ head: t("welcome.fix.unknown", { name }), text: t("welcome.fix.unknownSub") }),
  };
  return says[agent.state]();
}

export const readySaid = (agent: Found, account: string): Said =>
  ({ head: agent.name, text: account ? t("welcome.note.found", { account }) : t("welcome.note.foundPlain") });

export const countLine = (projects: number, chats: number) =>
  joinDots([tn("welcome.count.projects", projects), tn("welcome.projects.threads", chats)]);

export function projectsSaid(count: number, chats: number, names: string[], more: boolean): Said {
  const listed = joinParts(names) + (more ? t("welcome.note.etc") : "");
  return { head: countLine(count, chats), text: t("welcome.note.projects", { names: listed }) };
}

export const modeSaid = (mode: PermissionMode): Said =>
  ({ head: permissionLabel(mode), text: t("welcome.note.mode", { hint: permissionHint(mode) }) });

export function agentNames(names: string[]): string {
  const last = names[names.length - 1];
  if (names.length < 2 || last === undefined) return names.join("");
  return t("welcome.note.listed", { names: joinParts(names.slice(0, -1)), last });
}

const holdings = (machine: Machine) =>
  [agentNames(machine.agents.map((agent) => agent.name)), machine.projects > 0 ? tn("welcome.count.projects", machine.projects) : ""].filter(Boolean);

function onlineSaid(machine: Machine): string {
  const has = holdings(machine);
  if (has.length === 0) return t("welcome.machine.onlinePlain", { name: machine.name });
  return t("welcome.machine.online", { name: machine.name, holdings: agentNames(has) });
}

const machineWords: Record<Machine["state"], (machine: Machine) => string> = {
  online: onlineSaid,
  adding: (machine) => t("welcome.machine.adding", { name: machine.name }),
  offline: (machine) => t("welcome.machine.offline", { name: machine.name }),
  pending: (machine) => t("welcome.machine.pending", { name: machine.name }),
  denied: (machine) => t("welcome.machine.denied", { name: machine.name, detail: machine.detail }),
};

export const machineSaid = (machine: Machine): string => machineWords[machine.state](machine);

const machineLines: Record<Machine["state"], (machine: Machine) => string> = {
  online: (machine) => joinDots(holdings(machine)) || t("connection.online"),
  adding: () => t("welcome.machine.addingShort"),
  offline: () => t("welcome.machine.offlineShort"),
  pending: () => t("welcome.machine.pendingShort"),
  denied: (machine) => machine.detail,
};

export const machineLine = (machine: Machine): string => machineLines[machine.state](machine);
