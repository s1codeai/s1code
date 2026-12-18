import { Scroll, signal, untracked, View, type JSX } from "nsh";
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
  saveImportSelection,
} from "../../store/onboarding";
import { agents, LOCAL, localEnvironment, localOnline } from "../../store/session";
import { LocalConnectionIssue } from "../environments/LocalEnvironment";
import type { AgentView, ProjectCandidateView, SessionScanView } from "../../store/types";
import { AppMark } from "../../ui/AppMark";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { SettingCard } from "../../ui/Setting";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";
import { AgentSetupRow, FIRST_CLASS } from "./AgentSetup";
import { MainTitleBar } from "../shell/Chrome";
import { scrollbarTheme } from "../../ui/scrollbar";

const reopened = signal(false);
const dismissed = signal(false);

export const openWelcome = () => {
  dismissed.set(false);
  reopened.set(true);
};

export const welcomeVisible = () => !dismissed() && (reopened() || firstRunDecision().decision === "wizard");

export function trackFirstRun() {
  watch(() => firstRunDecision().persistCompletion, (shouldPersist) => {
    if (shouldPersist) persist(completeOnboarding());
  });
}

const rank = (agent: AgentView) => {
  const first = FIRST_CLASS.indexOf(agent.kind);
  if (first >= 0) return first;
  const order = { ready: 0, unauthenticated: 1, notInstalled: 2, checking: 3, disabled: 4 } as const;
  return FIRST_CLASS.length + order[agent.status];
};

const ordered = () => (localOnline() ? [...agents()] : []).sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));

function Section(props: { label: string; children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class="w-full flex-row gap-6 border-t border-line-1 pt-5">
      <View class="w-[96px] shrink-0 pt-2"><Txt size="small" tone="3">{props.label}</Txt></View>
      <View class="min-w-0 flex-1">{props.children}</View>
    </View>
  );
}

function Projects(props: { selection: () => Set<string>; setSelection: (next: Set<string>) => void; scan: () => SessionScanView | null; setScan: (next: SessionScanView | null) => void }) {
  const failure = signal<string | null>(null);
  const find = task(async () => {
    failure.set(null);
    const result = await agentSessionScan(LOCAL);
    if (result.error) {
      failure.set(failureText(result.error));
      return;
    }
    const saved = await readImportSelection(LOCAL).catch((error: unknown) => {
      console.error("Could not read import selection", error);
      return undefined;
    });
    if (saved === undefined) {
      failure.set(failureText(null));
      return;
    }
    const fresh = result.candidates.filter((candidate) => !candidate.alreadyImported);
    const remembered = (candidate: ProjectCandidateView) =>
      !saved || saved.keys.includes(candidate.path) || !saved.knownKeys.includes(candidate.path);
    const keys = saved?.optedOut ? [] : fresh.filter(remembered);
    props.setSelection(new Set(keys.map((candidate) => candidate.path)));
    props.setScan(result);
  });
  const candidates = () => (props.scan()?.candidates ?? []).filter((candidate) => !candidate.alreadyImported);
  const toggle = (candidate: ProjectCandidateView, checked: boolean) => {
    const next = new Set(props.selection());
    if (checked) next.add(candidate.path);
    else next.delete(candidate.path);
    props.setSelection(next);
    persist(saveImportSelection(LOCAL, { keys: [...next], knownKeys: candidates().map((item) => item.path), optedOut: next.size === 0 }));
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
            <Each of={candidates()} key={(candidate) => candidate.path}>
              {(candidate) => (
                <View testID={`welcome-project-${candidate().path}`} class="mx-3 flex-row items-center gap-3 border-t border-line-1 py-2">
                  <Checkbox label={candidate().title} checked={props.selection().has(candidate().path)} onChange={(checked) => toggle(candidate(), checked)} />
                  <View class="min-w-0 flex-1">
                    <Txt lines={1}>{candidate().title}</Txt>
                    <Txt size="code" tone="3" lines={1} shrink>{candidate().path}</Txt>
                  </View>
                  <Txt size="small" tone="3">{tn("welcome.projects.threads", candidate().threadCount)}</Txt>
                </View>
              )}
            </Each>
          </SettingCard>
        </If>
        <If when={props.scan()?.truncated}><Txt size="small" tone="warning">{t("welcome.projects.truncated")}</Txt></If>
      </View>
    </If>
  );
}

export function WelcomePage() {
  const selection = signal<Set<string>>(new Set());
  const scan = signal<SessionScanView | null>(null);
  const failure = signal<string | null>(null);
  const ready = () => localOnline() ? agents().filter((agent) => agent.status === "ready").length : 0;
  const firstNeedingWork = () => ordered().find((agent) => agent.status !== "ready" && agent.status !== "checking")?.agentId;
  const finish = task(async () => {
    failure.set(null);
    let imported = 0;
    let skipped = 0;
    for (const path of untracked(selection)) {
      const created = await createWelcomeProject(LOCAL, path);
      if (!created.ok || !created.id) {
        skipped += 1;
        continue;
      }
      const result = await agentSessionImport(LOCAL, created.id, path);
      imported += result.importedCount;
      skipped += result.skippedCount + (result.error ? 1 : 0);
    }
    try {
      await completeOnboarding();
    } catch {
      failure.set(t("welcome.finishFailed"));
      return;
    }
    await saveImportSelection(LOCAL, null).catch((error: unknown) => console.error("Could not clear import selection", error));
    dismissed.set(true);
    reopened.set(false);
    if (imported > 0) showToast(() => tn("welcome.imported", imported), { tone: "success" });
    if (skipped > 0) showToast(() => t("welcome.importPartial"), { tone: "error" });
  });
  const startLabel = () => {
    if (finish.busy()) return selection().size > 0 ? t("welcome.importing") : t("welcome.starting");
    if (ready() === 0) return t("welcome.startWithout");
    return selection().size > 0 ? tn("welcome.importAndStart", selection().size) : t("welcome.start");
  };
  return (
    <View testID="welcome" class="h-full flex-1 flex-col bg-background">
      <MainTitleBar />
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="flex-1" contentClass="items-center px-6 pb-14 pt-8">
        <View class="w-full max-w-[640px] gap-6">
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
