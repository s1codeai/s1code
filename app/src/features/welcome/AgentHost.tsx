import { batch, cleanup, computed, openUrl, platform, signal, untracked } from "nsh";
import { toggled } from "../../lib/collections";
import { watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { LOCAL } from "../../store/session";
import { refreshProvider } from "../../store/settings";
import { updateMachine } from "../../store/updates";
import type { AgentKind, AgentView } from "../../store/types";
import { agentSetup, browserSignIn, installGuides, terminalSignIn, type AgentSetup } from "../settings/providers/Setup";
import { API_KEY } from "../settings/providers/apiKey";
import { openProviderSettings } from "../settings/providers/selection";
import { updateProviders } from "../updates/actions";
import { agentStep, updateFailure } from "../updates/presentation";
import { agentState, askOf, onThisComputer, type Ask, type Flow } from "./model";

export type Host = {
  setup: AgentSetup;
  flow: () => Flow;
  failure: () => string | null;
  install: () => void;
  signIn: () => void;
  useKey: () => void;
  update: () => void;
  recheck: () => void;
  cancel: () => void;
};

const guides: Partial<Record<AgentKind, string>> = installGuides;
export const guideOf = (kind: AgentKind) => guides[kind];

export function openGuide(kind: AgentKind) {
  const url = guideOf(kind);
  if (url) void openUrl(url);
}

export const installed = signal<ReadonlySet<string>>(new Set());
const chained = new Set<string>();

export function AgentHost(props: { agent: AgentView; onInstall: () => void; register: (id: string, host: Host | null) => void }) {
  const id = props.agent.agentId;
  const setup = agentSetup(() => ({ envId: LOCAL, agentId: id }));
  const starting = signal<"install" | "auth" | null>(null);
  const updating = signal(false);
  const checking = signal(false);
  const opened = signal(false);
  let opens = false;
  let runs = 0;
  const begin = (kind: "install" | "auth", start: () => Promise<unknown>) => {
    const mine = ++runs;
    starting.set(kind);
    void start().finally(() => {
      if (mine === runs) starting.set(null);
    });
  };
  const maintenance = () => updateMachine(LOCAL)?.agents.find((entry) => entry.agentId === id);
  const page = computed(() => {
    const view = setup.auth();
    return view?.interaction?.url ?? view?.authorizationUrl ?? null;
  });
  watch(page, (url) => {
    if (!url) return opened.set(false);
    if (!opens) return;
    opens = false;
    opened.set(true);
    void openUrl(url).then((result) => result.opened, () => false).then((shown) => {
      if (!shown && untracked(page) === url) opened.set(false);
    });
  });
  const asking = (): Ask | null => {
    const view = setup.auth();
    if (view) return askOf(view, opened());
    return starting() === "auth" ? "wait" : null;
  };
  const flow = (): Flow => {
    const step = agentStep(maintenance()?.status);
    const running = updating() || step === "waiting" || step === "updating";
    const stopped = step === "failed" ? "failed" : null;
    return {
      install: setup.install()?.phase ?? (starting() === "install" ? "idle" : null),
      auth: asking(),
      terminal: setup.terminal() !== null,
      failed: setup.failure() !== null,
      update: running ? "running" : stopped,
      checking: checking(),
      fresh: installed().has(id),
    };
  };
  const signIn = () => {
    const kind = props.agent.kind;
    if (browserSignIn(kind)) {
      opens = platform.os !== "web";
      begin("auth", () => setup.runAuth());
    } else if (terminalSignIn(kind)) setup.runTerminal();
    else openProviderSettings({ envId: LOCAL, agentId: id });
  };
  const host: Host = {
    setup,
    flow,
    signIn,
    useKey: () => begin("auth", () => setup.runAuth(API_KEY)),
    failure: () => {
      const stopped = maintenance()?.failure;
      return setup.failure() ?? (stopped ? updateFailure(stopped) : null);
    },
    install: () => {
      batch(() => {
        installed.set(toggled(untracked(installed), id, true));
        props.onInstall();
      });
      chained.delete(id);
      begin("install", setup.runInstall);
    },
    update: () => {
      if (maintenance()?.oneClick === false) return openGuide(props.agent.kind);
      updating.set(true);
      void updateProviders(LOCAL, id).finally(() => updating.set(false));
    },
    recheck: () => {
      checking.set(true);
      void reportAsync(refreshProvider(id, LOCAL)).finally(() => checking.set(false));
    },
    cancel: () => {
      runs += 1;
      opens = false;
      starting.set(null);
      setup.cancel();
      setup.failure.set(null);
      if (!onThisComputer(props.agent)) installed.set(toggled(untracked(installed), id, false));
    },
  };
  props.register(id, host);
  cleanup(() => props.register(id, null));
  watch(() => installed().has(id) && setup.failure() === null && agentState(props.agent, flow()) === "signin", (due) => {
    if (!due || chained.has(id)) return;
    chained.add(id);
    signIn();
  });
  return <></>;
}
