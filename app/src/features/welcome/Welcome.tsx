import { batch, computed, Scroll, signal, untracked, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { task, watch } from "../../lib/reactive";
import { needsReconnect } from "../../shared/connection";
import { failureText } from "../../shared/failures";
import { persist } from "../../shared/feedback";
import {
  agentSessionImport,
  agentSessionScan,
  completeOnboarding,
  createWelcomeProject,
  firstRunDecision,
  readImportSelection,
  restoreImportPaths,
  saveImportSelection,
  startOnboarding,
} from "../../store/onboarding";
import { agents, LOCAL, localEnvironment, localOnline } from "../../store/session";
import { LocalConnectionIssue } from "../environments/LocalEnvironment";
import type { AgentView, ProjectCandidateView, SessionScanView } from "../../store/types";
import { AppMark } from "../../ui/AppMark";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { SettingCard } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { errorStatus, StatusLine } from "../../ui/Status";
import { recheckAgents } from "../settings/providers/recheck";
import { FIRST_CLASS } from "../settings/providers/Setup";
import { AgentSetupRow } from "./AgentSetup";
import { MainTitleBar } from "../shell/Chrome";
import { scrollbarTheme } from "../../ui/scrollbar";
import { logProblem } from "../../lib/problems";
import { NoticeHost } from "../../ui/TopNotice";
import { settingCell } from "../../ui/styles";

const reopened = signal(false);
const dismissed = signal(false);

export const openWelcome = () => {
  dismissed.set(false);
  reopened.set(true);
};

export const welcomeVisible = () => !dismissed() && (reopened() || firstRunDecision().decision === "wizard");

export function trackFirstRun() {
  watch(firstRunDecision, (gate) => {
    if (gate.persistCompletion) persist(completeOnboarding());
    else if (gate.decision === "wizard") void startOnboarding().catch((error: unknown) => logProblem("Could not save that setup has started", error));
  });
}

const rank = (agent: AgentView) => {
  const first = FIRST_CLASS.indexOf(agent.kind);
  if (first >= 0) return first;
  const order = { ready: 0, unauthenticated: 1, notInstalled: 2, checking: 3, disabled: 4 } as const;
  return FIRST_CLASS.length + order[agent.status];
};

const ordered = computed(() => (localOnline() ? [...agents()] : []).sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name)));

function Section(props: { label: string; children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class="w-full flex-row gap-6 border-t border-line-1 pt-5">
      <View class="w-24 shrink-0 pt-2"><Txt size="small" tone="3">{props.label}</Txt></View>
      <View class="min-w-0 flex-1">{props.children}</View>
    </View>
  );
}

function Projects(props: { selection: () => Set<string>; setSelection: (next: Set<string>) => void; scan: () => SessionScanView | null; setScan: (next: SessionScanView | null) => void }) {
  const failure = signal<string | null>(null);
  const candidates = computed(() => (props.scan()?.candidates ?? []).filter(candidate => !candidate.alreadyImported));
  const paths = computed(() => candidates().map(candidate => candidate.path));
  const find = task(async () => {
    failure.set(null);
    const result = await agentSessionScan(LOCAL);
    if (result.error) {
      failure.set(failureText(result.error));
      return;
    }
    const saved = await readImportSelection(LOCAL).catch((error: unknown) => {
      logProblem("Could not read import selection", error);
      return undefined;
    });
    if (saved === undefined) {
      failure.set(failureText(null));
      return;
    }
    batch(() => {
      props.setScan(result);
      props.setSelection(restoreImportPaths(paths(), saved));
    });
  });
  const toggle = (candidate: ProjectCandidateView, checked: boolean) => {
    const next = new Set(props.selection());
    if (checked) next.add(candidate.path);
    else next.delete(candidate.path);
    props.setSelection(next);
    persist(saveImportSelection(LOCAL, { keys: [...next], knownKeys: paths(), optedOut: next.size === 0 }));
  };
  return (
    <If when={props.scan()} else={
      <View class="flex-row items-center gap-3 py-2">
        <View class="min-w-0 flex-1">
          <If when={failure()} else={<Txt tone="2" lines={1} shrink>{t("welcome.projects.prompt")}</Txt>}>
            {(message) => <StatusLine status={errorStatus(message(), { testID: "welcome-projects-error" })} />}
          </If>
        </View>
        <Button variant="outline" label={t("welcome.projects.find")} busy={find.busy()} disabled={find.busy()} onPress={() => void find()} testID="welcome-projects-find" />
      </View>
    }>
      <View class="gap-2">
        <If when={candidates().length > 0} else={<Txt tone="3" testID="welcome-projects-none">{t("welcome.projects.none")}</Txt>}>
          <SettingCard>
            <VirtualRows each={candidates()} keyExtractor={candidate => candidate.path} estimatedItemSize={54}>
              {(candidate) => (
                <View testID={`welcome-project-${candidate().path}`} class={`flex-row items-center gap-3 py-2 ${settingCell}`}>
                  <Checkbox label={candidate().title} checked={props.selection().has(candidate().path)} onChange={(checked) => toggle(candidate(), checked)} />
                  <View class="min-w-0 flex-1">
                    <Txt lines={1}>{candidate().title}</Txt>
                    <Txt size="code" tone="3" lines={1} shrink>{candidate().path}</Txt>
                  </View>
                  <Txt size="small" tone="3">{tn("welcome.projects.threads", candidate().threadCount)}</Txt>
                </View>
              )}
            </VirtualRows>
          </SettingCard>
        </If>
        <If when={props.scan()?.truncated}><Txt size="small" tone="warning">{t("welcome.projects.truncated")}</Txt></If>
      </View>
    </If>
  );
}

export function WelcomePage() {
  recheckAgents(() => LOCAL);
  const selection = signal<Set<string>>(new Set());
  const scan = signal<SessionScanView | null>(null);
  const failure = signal<string | null>(null);
  const ready = computed(() => ordered().filter(agent => agent.status === "ready").length);
  const firstNeedingWork = computed(() => ordered().find(agent => agent.status !== "ready" && agent.status !== "checking")?.agentId);
  const finish = task(async () => {
    failure.set(null);
    let skipped = 0;
    for (const path of untracked(selection)) {
      const created = await createWelcomeProject(LOCAL, path);
      if (!created.ok || !created.id) {
        skipped += 1;
        continue;
      }
      const result = await agentSessionImport(LOCAL, created.id, path);
      skipped += result.skippedCount + (result.error ? 1 : 0);
    }
    try {
      await completeOnboarding();
    } catch {
      failure.set(t("welcome.finishFailed"));
      return;
    }
    await saveImportSelection(LOCAL, null).catch((error: unknown) => logProblem("Could not clear import selection", error));
    dismissed.set(true);
    reopened.set(false);
    if (skipped > 0) logProblem("Some conversations could not be imported", skipped);
  });
  const startLabel = () => {
    if (finish.busy()) return selection().size > 0 ? t("welcome.importing") : t("welcome.starting");
    if (ready() === 0) return t("welcome.startWithout");
    return selection().size > 0 ? tn("welcome.importAndStart", selection().size) : t("welcome.start");
  };
  return (
    <View testID="welcome" class="relative h-full flex-1 flex-col bg-background">
      <NoticeHost />
      <MainTitleBar />
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="flex-1" contentClass="items-center px-6 pb-14 pt-8">
        <View class="w-full max-w-160 gap-6">
          <View class="gap-3">
            <AppMark />
            <View class="flex-row flex-wrap items-baseline gap-x-2">
              <Txt size="heading" weight="medium" testID="welcome-headline">
                {ready() > 0 ? tn("welcome.headlineReady", ready()) : t("welcome.headline")}
              </Txt>
              <If when={ready() === 0}><Txt size="heading" tone="3">{t("welcome.headlineHint")}</Txt></If>
            </View>
          </View>
          <Section label={t("welcome.agents")} testID="welcome-agents">
            <If when={!needsReconnect(localEnvironment())} else={<LocalConnectionIssue />}>
              <If when={ordered().length === 0}><Txt tone="3">{t("welcome.agent.checking")}</Txt></If>
              <Each of={ordered()} key={(agent) => agent.agentId}>
                {(agent) => <AgentSetupRow agent={agent()} primary={agent().agentId === firstNeedingWork()} />}
              </Each>
            </If>
          </Section>
          <If when={ready() > 0}>
            <Section label={t("welcome.projects")} testID="welcome-projects">
              <Projects selection={selection} setSelection={selection.set} scan={scan} setScan={scan.set} />
            </Section>
          </If>
          <View class="w-full flex-row items-center justify-end gap-3 border-t border-line-1 pt-5">
            <View class="min-w-0 flex-1">
              <StatusLine status={errorStatus(failure())} hint={ready() === 0 ? t("welcome.projectsLater") : undefined} />
            </View>
            <Button variant="solid" label={startLabel()} busy={finish.busy()} disabled={finish.busy()} onPress={() => void finish()} testID="welcome-start" />
          </View>
        </View>
      </Scroll>
    </View>
  );
}
