import { batch, computed, keymap, openUrl, signal, untracked, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { toggled } from "../../lib/collections";
import { logProblem } from "../../lib/problems";
import { moment, sustained, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { connectionDetail, needsReconnect } from "../../shared/connection";
import { setSettingsOpen } from "../../shared/dialogs";
import { persist } from "../../shared/feedback";
import { environmentName } from "../../shared/names";
import { noticeFailed } from "../../shared/notices";
import {
  agentSessionScan,
  bringProjects,
  completeOnboarding,
  firstRunDecision,
  readImportSelection,
  restoreImportPaths,
  saveImportSelection,
  startOnboarding,
} from "../../store/onboarding";
import { setNewThreadTarget, startNewThread } from "../../store/selection";
import { agents, agentsIn, catalogReady, LOCAL, localEnvironment, localOnline, remoteEnvironments, settingsIn, workspacesIn } from "../../store/session";
import { agentSettings, saveChatDefaults } from "../../store/settings";
import { addProjectAt } from "../../store/threads";
import type { AgentKind, EnvironmentView, PermissionMode, SessionScanView, WelcomeImportSelection } from "../../store/types";
import { Button } from "../../ui/Button";
import { dialogShown } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import {
  AccountPill,
  INTRO_MS,
  landingColumn,
  LandingCode,
  LandingMark,
  LandingNote,
  landingRoom,
  LandingPage,
  LandingPeek,
  LandingRise,
  TrayQuestion,
} from "../../ui/Landing";
import { Chevron, motionEnabled } from "../../ui/motion";
import { Popover } from "../../ui/Popover";
import { ReturnKey } from "../../ui/ReturnKey";
import { createPen, Sentence } from "../../ui/Sentence";
import { NoticeHost } from "../../ui/TopNotice";
import { permissionModes } from "../composer/permission";
import { canRetry, copyDiagnostics, retry } from "../environments/actions";
import { openAddProject } from "../newthread/actions";
import { FolderChooserDialog, type FolderChoice } from "../newthread/FolderChooser";
import { projectBase } from "../newthread/projectQuery";
import { openSetting } from "../settings/navigation";
import { prefs, prefsHydration } from "../settings/prefs";
import { savePermission } from "../settings/projects/overrides";
import { recheckAgents } from "../settings/providers/recheck";
import { openProviderSettings } from "../settings/providers/selection";
import { FIRST_CLASS, SetupPanel } from "../settings/providers/Setup";
import { accountIdentity } from "../settings/providers/status";
import { MainTitleBar } from "../shell/Chrome";
import { baseName } from "../thread/paths";
import { AgentHost, guideOf, installed, openGuide, type Host } from "./AgentHost";
import { WelcomeFoot } from "./Foot";
import {
  actsOf,
  asksHere,
  chatsOf,
  found,
  idle,
  noteOf,
  ordered,
  remoteFirst,
  sentence,
  shelves,
  stageOf,
  stillLooking,
  type Acts,
  type FixAction,
  type FixLink,
  type Found,
  type Key,
  type Machine,
  type MachineState,
  type Note,
  type Scene,
} from "./model";
import { accountName, AgentsPop, GuideLinks, MachinesPop, ModePop, ProjectsPop, type Guide } from "./Popovers";
import { agentNames, fixLabels, linkLabels, machineSaid, modeSaid, phrases, projectsSaid, readySaid, runningLabels, spaced, trouble, type Said } from "./words";

const LETTER_HOLD = 540;
const INTRO_REST = INTRO_MS - LETTER_HOLD;
const LEAVE_MS = 240;
const SETTLE_MS = 2500;

const reopened = signal(false);
const dismissed = signal(false);
const departing = signal(false);
let written = false;

const modeChoice = signal<PermissionMode | null>(null);
const preferred = signal<string | null>(null);
const picked = signal<ReadonlySet<string> | null>(null);
const folder = signal<string | null>(null);
const cloneLater = signal(false);
const installHere = signal(false);
const scan = signal<SessionScanView | null>(null);
const kept = signal<WelcomeImportSelection | null>(null);
const history = signal<Scene["history"]>("idle");
const rereading = signal(false);
let reading: Promise<void> = Promise.resolve();

export const openWelcome = () => {
  written = false;
  batch(() => {
    modeChoice.set(null);
    preferred.set(null);
    picked.set(null);
    folder.set(null);
    cloneLater.set(false);
    installHere.set(false);
    scan.set(null);
    kept.set(null);
    history.set("idle");
    rereading.set(false);
    dismissed.set(false);
    reopened.set(true);
  });
};

export const welcomeSettling = () =>
  !dismissed() && !reopened() && prefsHydration() === "ready" && !prefs().onboarding_completed_at && firstRunDecision().decision === "pending";

export const welcomeVisible = () =>
  !dismissed() && (reopened() || firstRunDecision().decision === "wizard" || (welcomeSettling() && needsReconnect(localEnvironment())));

export const welcomeShown = () => welcomeSettling() || welcomeVisible() || departing();

export function trackFirstRun() {
  watch(firstRunDecision, (gate) => {
    if (gate.persistCompletion) persist(completeOnboarding());
    else if (gate.decision === "wizard") void startOnboarding().catch((error: unknown) => logProblem("Could not save that setup has started", error));
  });
}

const shelf = computed(() => shelves(scan()?.candidates ?? [], Date.now()));
const everyone = computed(() => [...shelf().main, ...shelf().rest]);
const suggested = computed((): ReadonlySet<string> => {
  const main = new Set(shelf().main.map((candidate) => candidate.path));
  const saved = kept();
  const restored = restoreImportPaths(everyone().map((candidate) => candidate.path), saved);
  return new Set([...restored].filter((path) => main.has(path) || saved?.keys.includes(path) === true));
});
const selection = () => picked() ?? suggested();
const chosen = computed(() => everyone().filter((candidate) => selection().has(candidate.path)));

function readHistory(again: boolean) {
  batch(() => {
    history.set("reading");
    rereading.set(again);
  });
  reading = (async () => {
    const result = await agentSessionScan(LOCAL);
    if (result.error) {
      history.set("failed");
      return;
    }
    const saved = await readImportSelection(LOCAL).catch((error: unknown) => {
      logProblem("Could not read import selection", error);
      return null;
    });
    batch(() => {
      scan.set(result);
      kept.set(saved);
      history.set("ok");
    });
  })().catch((error: unknown) => {
    logProblem("Could not read agent history", error);
    history.set("failed");
  });
}

function keepSelection(next: ReadonlySet<string>) {
  picked.set(next);
  persist(saveImportSelection(LOCAL, { keys: [...next], knownKeys: everyone().map((candidate) => candidate.path), optedOut: next.size === 0 }));
}

type Plan = { paths: string[] | null; mode: PermissionMode | null; agent: string | null; folder: string | null; clone: boolean };

async function carryOver(plan: Plan) {
  if (plan.mode) void persist(savePermission(LOCAL, plan.mode));
  if (plan.agent) void persist(saveChatDefaults(LOCAL, { agent_id: plan.agent }));
  if (plan.paths === null) await reading;
  const skipped = await bringProjects(LOCAL, plan.paths ?? [...untracked(suggested)]);
  await saveImportSelection(LOCAL, null).catch((error: unknown) => logProblem("Could not clear import selection", error));
  if (skipped > 0) noticeFailed(() => tn("welcome.notice.skipped", skipped));
  const path = plan.folder;
  if (path) {
    const added = await addProjectAt(path, LOCAL);
    if (added.ok && added.id) setNewThreadTarget({ envId: LOCAL, projectId: added.id });
    else noticeFailed(() => t("welcome.notice.folder", { name: baseName(path) }));
  }
  if (plan.clone) openAddProject("clone");
}

function leave(plan: Plan | null) {
  void persist(completeOnboarding());
  batch(() => {
    dismissed.set(true);
    reopened.set(false);
    departing.set(untracked(motionEnabled));
  });
  if (plan) void carryOver(plan).catch((error: unknown) => logProblem("Could not finish setting up", error));
}

export function leaveWelcome() {
  if (untracked(welcomeVisible)) leave(null);
}

const machineStates: Record<EnvironmentView["connection"], MachineState> = {
  online: "online",
  connecting: "adding",
  reconnecting: "offline",
  available: "offline",
  offline: "offline",
  blocked: "denied",
};

function machineOf(env: EnvironmentView): Machine {
  const list = agentsIn(env.envId);
  const ready = list.filter((agent) => agent.status === "ready");
  const settled = ready.length > 0 || (list.length > 0 && !list.some(stillLooking));
  const reached = env.connection === "online" && !settled ? "adding" : machineStates[env.connection];
  return {
    id: env.envId,
    name: environmentName(env),
    state: env.failure === "approvalPending" && env.connection !== "online" ? "pending" : reached,
    agents: ready.map((agent) => ({ kind: agent.kind, name: agent.name })),
    projects: workspacesIn(env.envId).length,
    detail: connectionDetail(env),
  };
}

type Pop = "agents" | "projects" | "mode" | "machines";
const pops: Record<string, Pop> = { more: "agents", projects: "projects", mode: "mode", machines: "machines" };
const popOf = (id: string): Pop | undefined => (id.startsWith("agent:") ? "agents" : pops[id]);

type Told = Said & { id: string; busy?: boolean; failed?: boolean };
type Link = { id: string; label: string; outside?: boolean; fold?: boolean; run: () => void };

function Page(props: { intro: boolean }) {
  recheckAgents(() => LOCAL);
  const pen = createPen();
  const introTimer = pending();
  const tap = pending();
  const instant = written;
  written = true;
  const opening = signal(props.intro);
  const quick = signal(instant);
  if (props.intro) {
    pen.hold(INTRO_REST);
    introTimer.after(INTRO_REST, () => opening.set(false));
  }
  if (instant) introTimer.after(400, () => quick.set(false));

  const hosts = signal<ReadonlyMap<string, Host>>(new Map());
  const register = (id: string, host: Host | null) => hosts.update((map) => {
    const next = new Map(map);
    if (host) next.set(id, host);
    else next.delete(id);
    return next;
  });
  const local = computed(() => (localOnline() ? agents() : []));
  const roster = computed(() => {
    const list = local().flatMap((agent) => {
      const entry = found(agent, hosts().get(agent.agentId)?.flow() ?? { ...idle, fresh: installed().has(agent.agentId) });
      return entry ? [entry] : [];
    });
    return ordered(list, preferred() ?? settingsIn(LOCAL).defaultAgentId);
  });
  const viewOf = (id: string) => local().find((agent) => agent.agentId === id);
  const machines = computed(() => remoteEnvironments().filter((env) => env.enabled).map(machineOf));

  const offline = () => needsReconnect(localEnvironment());
  const tried = signal(false);
  const retryHold = moment<true>(1200);
  const retrying = () => {
    const env = localEnvironment();
    return retryHold.value() === true || (env !== undefined && offline() && !canRetry(env));
  };
  const late = sustained(() => history() === "reading", 1400);
  watch(localOnline, (online) => {
    if (!online) return;
    tried.set(false);
    if (untracked(history) === "idle") readHistory(false);
  });
  const scene = computed((): Scene => ({
    offline: offline(),
    retrying: retrying(),
    stuck: tried() && !retrying(),
    looking: !offline() && (!localOnline() || !catalogReady() || local().some(stillLooking)),
    agents: roster(),
    machines: machines(),
    installHere: installHere(),
    history: history(),
    historyLate: late() || rereading(),
  }));
  const slow = sustained(() => scene().looking, 3000);
  const stage = computed(() => stageOf(scene()));
  const mode = () => modeChoice() ?? settingsIn(LOCAL).defaultPermission;
  const folderName = () => {
    if (cloneLater()) return t("welcome.token.clone");
    const path = folder();
    return path ? baseName(path) : null;
  };
  const words = computed(phrases);
  const draft = computed(() => sentence({
    scene: scene(),
    spaced: spaced(),
    phrases: words(),
    chosen: chosen().map((candidate) => candidate.title),
    shelved: everyone().length,
    folder: folderName(),
    mode: mode(),
  }));
  const acts = computed((): Acts => actsOf(scene(), pen.writing()));

  const open = signal<Pop | null>(null);
  const anchor = signal<string | null>(null);
  const anchorView = signal<ViewRef | null>(null);
  const hover = signal<string | null>(null);
  let shut = { id: "", at: 0 };
  const close = () => {
    if (untracked(open) === null) return;
    shut = { id: untracked(anchor) ?? "", at: performance.now() };
    batch(() => {
      open.set(null);
      anchor.set(null);
    });
  };
  const onToken = (id: string, view: ViewRef | undefined) => {
    const which = popOf(id);
    const again = shut.id === id && performance.now() - shut.at < 300;
    shut = { id: "", at: 0 };
    if (!which || again) return;
    if (open() === which && anchor() === id) return close();
    batch(() => {
      open.set(which);
      anchor.set(id);
      anchorView.set(view ?? null);
    });
  };
  const shutOn = (which: Pop) => (next: boolean) => {
    if (!next && untracked(open) === which) close();
  };

  const commandOpen = signal(false);
  const othersOpen = signal(false);
  const folderChoice = signal<FolderChoice | null>(null);
  const down = signal(false);
  let pressKey: (() => void) | undefined;

  const fixes: Record<FixAction, (host: Host) => void> = {
    signIn: (host) => host.signIn(),
    reinstall: (host) => host.install(),
    update: (host) => host.update(),
    recheck: (host) => host.recheck(),
  };
  const fix = (agent: Found, action: FixAction) => {
    close();
    const host = hosts().get(agent.id);
    if (host) fixes[action](host);
  };
  const install = (id: string) => {
    close();
    hosts().get(id)?.install();
  };
  const retryLocal = () => {
    const env = localEnvironment();
    if (!env || !canRetry(env)) return;
    tried.set(true);
    retryHold.show(true);
    retry(env);
  };
  const enter = () => {
    const far = remoteFirst(scene());
    if (far) {
      startNewThread({ envId: far.id, projectId: null });
      return leave(null);
    }
    if (!reopened()) startNewThread({ envId: LOCAL, projectId: null });
    const first = roster().find((agent) => agent.state === "ready");
    const wanted = preferred();
    const brings = everyone().length > 0;
    leave({
      paths: history() === "reading" ? null : chosen().map((candidate) => candidate.path),
      mode: modeChoice() !== null && modeChoice() !== settingsIn(LOCAL).defaultPermission ? modeChoice() : null,
      agent: wanted !== null && wanted === first?.id && wanted !== settingsIn(LOCAL).defaultAgentId ? wanted : null,
      folder: brings || cloneLater() ? null : folder(),
      clone: !brings && cloneLater(),
    });
  };
  const primary = () => {
    const key = acts().key;
    if (!key) return;
    switch (key.kind) {
      case "enter":
        return key.live ? enter() : pen.finish();
      case "retry":
        return key.busy ? undefined : retryLocal();
      case "fix":
        return fix(key.agent, key.action);
      case "running":
      case "joining":
      case "looking":
        return undefined;
    }
  };
  const keyLabel = (key: NonNullable<Key>): string => {
    switch (key.kind) {
      case "enter":
        return t("welcome.enter");
      case "retry":
        return t("welcome.retry");
      case "fix":
        return fixLabels[key.action](key.agent.name);
      case "running":
        return runningLabels[key.action](key.agent.name);
      case "joining":
        return t("welcome.machine.adding", { name: key.machine.name });
      case "looking":
        return t("welcome.looking");
    }
  };
  const keyBusy = (key: NonNullable<Key>) => key.kind === "running" || key.kind === "joining" || key.kind === "looking" || (key.kind === "retry" && key.busy);

  keymap.bind("enter", () => {
    if (dialogShown() || departing()) return;
    if (open() !== null) return close();
    if (pen.writing()) return pen.finish();
    const key = acts().key;
    if (!key || keyBusy(key)) return;
    down.set(true);
    tap.after(90, () => {
      down.set(false);
      pressKey?.();
    });
  });
  const turnMode = (by: number) => {
    const next = permissionModes[Math.max(0, Math.min(permissionModes.length - 1, permissionModes.indexOf(mode()) + by))];
    if (next && next !== mode()) modeChoice.set(next);
  };
  watch(() => open() !== null, (active) => {
    if (active) return keymap.bind("escape", close, { when: "always", overFocused: true });
  });
  watch(() => open() === "mode" || (open() === null && hover() === "mode"), (active) => {
    if (active) return keymap.bind({ arrowup: () => turnMode(-1), arrowdown: () => turnMode(1) }, { when: "always", overFocused: true });
  });

  const accounts = computed(() => local().filter((agent) =>
    FIRST_CLASS.includes(agent.kind) && agent.enabled && !roster().some((entry) => entry.id === agent.agentId)
      && !agentSettings(agent.agentId, LOCAL).binaryPath.trim()));
  const guides = computed((): Guide[] => {
    const seen = new Set<AgentKind>();
    return local().flatMap((agent) => {
      const offered = !FIRST_CLASS.includes(agent.kind) && guideOf(agent.kind) !== undefined && !seen.has(agent.kind)
        && !roster().some((entry) => entry.kind === agent.kind);
      seen.add(agent.kind);
      return offered ? [{ kind: agent.kind, name: agent.name }] : [];
    });
  });

  const current = () => {
    const now = stage();
    return now.kind === "fix" ? now.agent : undefined;
  };
  const currentId = computed(() => current()?.id);
  watch(currentId, () => commandOpen.set(false));
  const authUrl = (agent: Found) => {
    const view = hosts().get(agent.id)?.setup.auth();
    return view?.interaction?.url ?? view?.authorizationUrl ?? undefined;
  };
  const fixLink: Record<FixLink, (agent: Found) => Link | null> = {
    apiKey: (agent) => ({ id: "apiKey", label: linkLabels.apiKey(), run: () => hosts().get(agent.id)?.useKey() }),
    reopen: (agent) => {
      const url = authUrl(agent);
      return url ? { id: "reopen", label: linkLabels.reopen(), run: () => void openUrl(url) } : null;
    },
    cancel: (agent) => ({ id: "cancel", label: linkLabels.cancel(), run: () => hosts().get(agent.id)?.cancel() }),
    guide: (agent) => (guideOf(agent.kind) ? { id: "guide", label: linkLabels.guide(), outside: true, run: () => openGuide(agent.kind) } : null),
    another: (agent) => ({ id: "another", label: linkLabels.another(), run: () => hosts().get(agent.id)?.cancel() }),
    command: (agent) => (hosts().get(agent.id)?.setup.install()?.installCommand
      ? { id: "command", label: linkLabels.command(), run: () => commandOpen.set(!commandOpen()) }
      : null),
    locate: (agent) => ({ id: "locate", label: linkLabels.locate(), run: () => openProviderSettings({ envId: LOCAL, agentId: agent.id, action: "locate" }) }),
  };
  const linkOf = (link: Acts["links"][number]): Link | null => {
    switch (link.kind) {
      case "fix":
        return { id: `fix-${link.action}`, label: fixLabels[link.action](link.agent.name), run: () => fix(link.agent, link.action) };
      case "link":
        return fixLink[link.link](link.agent);
      case "reread":
        return { id: "reread", label: t("welcome.link.reread"), run: () => readHistory(true) };
      case "installHere":
        return { id: "installHere", label: t("welcome.link.installHere"), run: () => installHere.set(true) };
      case "useRemote":
        return { id: "useRemote", label: t("welcome.link.useRemote", { name: link.machine.name }), run: () => installHere.set(false) };
      case "diagnose": {
        const env = localEnvironment();
        return env ? { id: "diagnose", label: t("welcome.link.diagnose"), run: () => copyDiagnostics(env) } : null;
      }
      case "others":
        return guides().length > 0 ? { id: "others", label: t("welcome.link.others"), fold: true, run: () => othersOpen.set(!othersOpen()) } : null;
      case "locate":
        return { id: "locateAny", label: t("welcome.link.locate"), run: () => openProviderSettings() };
    }
  };
  const links = computed(() => acts().links.flatMap((link) => {
    const made = linkOf(link);
    return made ? [made] : [];
  }));

  const told = (note: Note): Told => {
    switch (note.code) {
      case "historyReading":
        return { id: "hread", head: t("welcome.note.reading"), text: t("welcome.note.readingSub"), busy: true };
      case "historyFailed":
        return { id: "hfail", head: t("welcome.note.readFailed"), text: t("welcome.note.readFailedSub") };
      case "folderPicked":
        return cloneLater() ? { id: "clone", text: t("welcome.pop.cloneLater") } : { id: "folder", text: t("welcome.note.picked", { name: note.name }) };
      case "folderEmpty":
        return { id: "folder0", head: t("welcome.note.where"), text: t("welcome.note.whereSub") };
      case "projectsNone":
        return { id: "p0", text: t("welcome.note.noProjects") };
      case "projects":
        return { id: "p", ...projectsSaid(note.count, note.chats, note.names, note.more) };
      case "mode":
        return { id: `m-${note.mode}`, ...modeSaid(note.mode) };
      case "skip":
        return { id: "skip", text: t("welcome.note.skip") };
      case "more":
        return { id: "more", text: t("welcome.note.more", { names: agentNames(note.names), first: note.first }) };
      case "agentReady": {
        const view = viewOf(note.agent.id);
        return { id: `a-${note.agent.id}`, ...readySaid(note.agent, view ? accountIdentity(view) : "") };
      }
      case "fix":
        return {
          id: `fix-${note.agent.id}-${note.agent.state}${note.agent.late ? "-late" : ""}`,
          text: trouble(note.agent, hosts().get(note.agent.id)?.failure() ?? null),
          failed: note.agent.state === "failed" || note.agent.late,
        };
      case "machine":
        return { id: `mh-${note.machine.id}-${note.machine.state}`, text: machineSaid(note.machine), busy: note.machine.state === "adding" };
      case "machines":
        return { id: "mh-n", text: t("welcome.machine.several", { on: note.online, off: note.offline }) };
      case "offline": {
        if (note.busy || (!note.stuck && localEnvironment()?.connection === "reconnecting")) return { id: "offb", text: t("welcome.note.retrying"), busy: true };
        return note.stuck ? { id: "off2", text: connectionDetail(localEnvironment()) } : { id: "off", text: t("welcome.note.offline") };
      }
      case "looking":
        return { id: "look", text: t("welcome.note.looking") };
      case "none":
        return { id: "none", text: t("welcome.note.none") };
      case "away":
        return { id: "away", text: t("welcome.machine.away", { name: note.machine.name }) };
      case "remoteFirst":
        return { id: "rf", text: t("welcome.machine.first", { name: note.machine.name }) };
      case "stillLooking":
        return { id: "slow", text: t("welcome.note.stillLooking"), busy: true };
    }
  };
  const note = computed(() => {
    const made = noteOf({
      scene: scene(),
      rest: open() !== null ? anchor() : hover(),
      slow: slow(),
      chosen: chosen().map((candidate) => ({ name: candidate.title, chats: chatsOf(candidate) })),
      shelved: everyone().length,
      folder: folderName(),
      mode: mode(),
    });
    return made ? told(made) : null;
  });

  const panel = () => {
    const agent = current();
    const view = agent && viewOf(agent.id);
    const host = agent && hosts().get(agent.id);
    if (!view || !host) return undefined;
    return host.setup.terminal() || (host.setup.auth() && asksHere(agent.ask)) ? { view, host } : undefined;
  };
  const command = () => {
    const agent = current();
    return commandOpen() && agent ? hosts().get(agent.id)?.setup.install()?.installCommand ?? undefined : undefined;
  };

  const pickFolder = () => {
    close();
    folderChoice.set({
      envId: LOCAL,
      start: projectBase(LOCAL),
      title: t("addProject.chooseWorking"),
      confirm: t("addProject.pickHere"),
      onChoose: (path) => {
        batch(() => {
          folder.set(path);
          cloneLater.set(false);
          folderChoice.set(null);
        });
      },
    });
  };
  const manage = () => {
    close();
    openSetting("machines");
    setSettingsOpen(true);
  };
  const hushed = () => open() !== null || opening() || (draft().full && pen.writing());

  return (
    <LandingPage
      testID="welcome"
      chrome={<><NoticeHost /><MainTitleBar left={false} /></>}
      joined={panel() !== undefined}
      keyed={acts().key !== null}
      hushed={hushed()}
      veiled={opening()}
      sentence={
        <Sentence testID="welcome-sentence" lines={draft().lines} pen={pen} spaced={spaced()} instant={instant} caret={!opening()}
          open={open() !== null ? anchor() : null} onToken={onToken} onPeek={hover.set} />
      }
      tray={
        <If when={stage().kind === "none" && !draft().full && accounts().length > 0}>
          <LandingRise delay={120} lift={8} class="mt-3">
            <TrayQuestion text={t("welcome.tray.question")} />
            <View class="flex-row flex-wrap gap-2">
              <Each of={accounts()} key={(agent) => agent.agentId}>
                {(agent) => (
                  <AccountPill kind={agent().kind} title={accountName(agent())} detail={t("welcome.tray.installs", { name: agent().name })}
                    testID={`welcome-install-${agent().agentId}`} onPress={() => install(agent().agentId)} />
                )}
              </Each>
            </View>
          </LandingRise>
        </If>
      }
      acts={
        <>
          <If when={acts().key}>
            {(key) => (
              <ReturnKey testID="welcome-key" label={keyLabel(key())} busy={keyBusy(key())} down={down()} instant={quick()}
                pressRef={(press) => { pressKey = press; }} onPress={primary} />
            )}
          </If>
          <View classList={{ "ml-1.5": acts().key !== null, "-ml-3": acts().key === null }}>
            <LandingPeek id="skip" onPeek={hover.set}>
              <Button quiet="3" label={t("welcome.skip")} testID="welcome-skip" onPress={() => leave(null)} />
            </LandingPeek>
          </View>
        </>
      }
      links={
        <Each of={links()} key={(link) => link.id}>
          {(link) => (
            <Button
              quiet="3"
              label={link().label}
              testID={`welcome-link-${link().id}`}
              trailing={
                <If when={link().outside} else={<If when={link().fold}><Chevron open={othersOpen()} size={12} tone="4" /></If>}>
                  <Icon name="external" size={14} tone="4" />
                </If>
              }
              onPress={link().run}
            />
          )}
        </Each>
      }
      note={
        <If when={note()}>
          {(said) => <LandingNote testID="welcome-note" id={said().id} head={said().head} text={said().text} busy={said().busy} failed={said().failed} />}
        </If>
      }
      extra={
        <>
          <If when={panel()}>
            {(entry) => (
              <View class="mt-3 gap-2" classList={{ "max-w-120": !entry().host.setup.terminal(), "max-w-155": !!entry().host.setup.terminal() }}>
                <SetupPanel envId={LOCAL} agent={entry().view} setup={entry().host.setup} status={false} terminalHeight={landingRoom()} testID="welcome" />
              </View>
            )}
          </If>
          <If when={command()}>{(text) => <LandingCode text={text()} testID="welcome-command" />}</If>
          <If when={othersOpen() && stage().kind === "none" && !draft().full}>
            <View class="-ml-2 mt-2 flex-row flex-wrap items-center gap-1">
              <GuideLinks guides={guides()} onGuide={openGuide} />
            </View>
          </If>
        </>
      }
      foot={<WelcomeFoot machines={machines()} hover={open() === null ? hover() : null} onPeek={hover.set} onManage={manage} />}
    >
      <Each of={local()} key={(agent) => agent.agentId}>
        {(agent) => <AgentHost agent={agent()} register={register} onInstall={() => installHere.set(true)} />}
      </Each>
      <Popover open={open() === "agents"} anchor={anchorView()} onOpenChange={shutOn("agents")} size="large">
        <AgentsPop
          agents={roster()}
          views={local()}
          accounts={accounts()}
          guides={guides()}
          onDefault={(id) => {
            preferred.set(id);
            close();
          }}
          onFix={fix}
          onInstall={install}
          onGuide={openGuide}
        />
      </Popover>
      <Popover open={open() === "projects"} anchor={anchorView()} onOpenChange={shutOn("projects")} size="large">
        <ProjectsPop
          history={history()}
          main={shelf().main}
          rest={shelf().rest}
          selection={selection()}
          truncated={scan()?.truncated === true}
          folder={folderName()}
          clone={cloneLater()}
          onToggle={(path) => keepSelection(toggled(selection(), path))}
          onAll={(paths, on) => keepSelection(paths.reduce((next, path) => toggled(next, path, on), selection()))}
          onFolder={pickFolder}
          onClone={() => {
            batch(() => {
              cloneLater.set(!cloneLater());
              folder.set(null);
            });
            close();
          }}
          onReread={() => {
            close();
            readHistory(true);
          }}
        />
      </Popover>
      <Popover open={open() === "mode"} anchor={anchorView()} onOpenChange={shutOn("mode")} size="large">
        <ModePop mode={mode()} onMode={(next) => {
          modeChoice.set(next);
          close();
        }} />
      </Popover>
      <Popover open={open() === "machines"} anchor={anchorView()} onOpenChange={shutOn("machines")} size="large">
        <MachinesPop machines={machines()} onManage={manage} />
      </Popover>
      <FolderChooserDialog choice={folderChoice()} onClose={() => folderChoice.set(null)} />
    </LandingPage>
  );
}

export function WelcomeLayer() {
  const timer = pending();
  watch(departing, (leaving) => {
    if (leaving) timer.after(LEAVE_MS, () => departing.set(false));
  });
  const intro = untracked(motionEnabled) && !untracked(reopened) && !written;
  const slow = sustained(welcomeSettling, SETTLE_MS);
  const held = sustained(() => true, LETTER_HOLD);
  const ready = () => welcomeVisible() || slow() || departing();
  const started = computed((was: boolean | undefined) => was === true || (ready() && (!intro || held())));
  const marked = signal(intro);
  const markTimer = pending();
  watch(started, (on) => {
    if (on && intro) markTimer.after(INTRO_REST, () => marked.set(false));
  });
  return (
    <View
      testID="welcome-layer"
      class="absolute inset-0 bg-background transition-opacity duration-200 ease-out"
      classList={{ "opacity-0 pointer-events-none": departing() }}
    >
      <If when={started()}><Page intro={intro} /></If>
      <If when={marked()}><LandingMark column={landingColumn()} leaving={started()} arrived={false} /></If>
    </View>
  );
}
