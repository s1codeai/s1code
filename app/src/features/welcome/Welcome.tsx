import { batch, computed, keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { chooseLocale, localeChoice, localeOptions } from "../../i18n/locale";
import { sustained, task } from "../../lib/reactive";
import { logShownFailure } from "../../lib/problems";
import { needsReconnect } from "../../shared/connection";
import { persist } from "../../shared/feedback";
import { noticeImported } from "../../shared/notices";
import { environmentName } from "../../shared/names";
import { shortcuts } from "../../shared/shortcuts";
import { completeOnboarding, waitForImportedProject } from "../../store/onboarding";
import { agents, environmentOf, LOCAL, localEnvironment, localOnline } from "../../store/session";
import { startNewThread } from "../../store/selection";
import type { AgentView } from "../../store/types";
import { AppMark } from "../../ui/AppMark";
import { Button } from "../../ui/Button";
import { isNarrow } from "../../ui/layout";
import { Select } from "../../ui/Select";
import { SettingCard } from "../../ui/Setting";
import { errorStatus, StatusLine } from "../../ui/Status";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { NoticeHost } from "../../ui/TopNotice";
import { scrollbarTheme } from "../../ui/scrollbar";
import { settingCell } from "../../ui/styles";
import { LocalConnectionIssue } from "../environments/LocalEnvironment";
import { openAddMachine } from "../environments/AddMachine";
import { openPairDialog } from "../environments/actions";
import { recheckAgents } from "../settings/providers/recheck";
import { FIRST_CLASS } from "../settings/providers/Setup";
import { AgentSetupRow } from "./AgentSetup";
import { projectImports } from "./imports";
import { Projects } from "./Projects";
import { prefsHydration } from "../settings/prefs";
import { restoreClientStorage } from "../shell/storage";
import { checkingFirstRun, enterWorkspace, finishingWelcome, leaveWelcome, type Visit } from "./visit";

export function FirstRun() {
  const slow = sustained(checkingFirstRun, 4_000);
  const unreadable = () => prefsHydration() === "failed";
  const retry = task(() => restoreClientStorage("launch"));
  return (
    <View testID="welcome-pending" class="h-full flex-1 bg-background">
      <TitleBar left right />
      <View class="flex-1 items-center justify-center px-6 pb-10">
        <View class="w-full max-w-96 items-center gap-3">
          <AppMark />
          <If when={unreadable() || slow()}>
            <Txt size="heading" weight="medium">{unreadable() ? t("welcome.loadFailed") : t("connection.connecting")}</Txt>
            <If when={unreadable()} else={<LocalConnectionIssue />}>
              <Txt tone="3">{t("welcome.storageHint")}</Txt>
            </If>
            <View class="flex-row flex-wrap items-center justify-center gap-2">
              <Button label={t("welcome.continue")} testID="welcome-continue" variant="outline" disabled={retry.busy()} onPress={enterWorkspace} />
              <If when={unreadable()}>
                <Button label={t("remote.retry")} testID="welcome-retry" variant="solid" busy={retry.busy()} disabled={retry.busy()} onPress={() => void retry()} />
              </If>
            </View>
          </If>
        </View>
      </View>
    </View>
  );
}

const rank = (agent: AgentView) => {
  const first = FIRST_CLASS.indexOf(agent.kind);
  if (first >= 0) return first;
  const order = { ready: 0, unauthenticated: 1, notInstalled: 2, checking: 3, disabled: 4 } as const;
  return FIRST_CLASS.length + order[agent.status];
};

const ordered = computed(() => (localOnline() ? [...agents()] : []).sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name)));

function Agents() {
  recheckAgents(() => LOCAL);
  const primary = computed(() => ordered().find(agent => agent.status !== "ready" && agent.status !== "checking")?.agentId);
  return (
    <View testID="welcome-agents" class="gap-2">
      <Txt weight="medium">{t("welcome.agents")}</Txt>
      <If when={!needsReconnect(localEnvironment())} else={<LocalConnectionIssue />}>
        <If when={ordered().length === 0}><Txt tone="3">{t("welcome.agent.checking")}</Txt></If>
        <SettingCard>
          <Each of={ordered()} key={(agent) => agent.agentId}>
            {(agent) => <View class={settingCell}>
              <AgentSetupRow agent={agent()} primary={agent().agentId === primary()} />
            </View>}
          </Each>
        </SettingCard>
      </If>
    </View>
  );
}

export function WelcomePage(props: { visit: Visit }) {
  const visit = props.visit;
  const { envId, from } = visit;
  const reviewing = from === "projects";
  const ready = computed(() => ordered().filter(agent => agent.status === "ready").length);
  const projects = () => reviewing || ready() > 0;
  const hint = () => ready() > 0 ? tn("welcome.headlineReady", ready()) : t("welcome.headlineHint");
  const history = projectImports(envId, projects, reviewing);
  const opening = signal(false);
  const failure = signal<string | null>(null);
  const canImport = () => projects() && history.writable() && history.selected().size > 0;
  const back = () => {
    if (from !== "first" && !finishingWelcome()) leaveWelcome(visit, true);
  };
  keymap.bind(shortcuts.close, back, { when: "notEditing" });
  const finish = task(async (skip = false) => {
    finishingWelcome.set(true);
    failure.set(null);
    try {
      if (!skip && canImport() && !await history.run()) return;
      if (from === "first") await completeOnboarding();
      if (!skip && history.scan() && history.writable() && projects()) await history.clear();
      const projectId = history.landing();
      opening.set(!!projectId);
      const arrived = projectId && await waitForImportedProject(envId, projectId);
      batch(() => {
        leaveWelcome(visit, reviewing && !arrived);
        if (projectId && arrived) startNewThread({ envId, projectId });
      });
      noticeImported(history.imported());
    } catch (error) {
      logShownFailure("Could not finish setup", error);
      failure.set(t("welcome.finishFailed"));
    } finally {
      opening.set(false);
      finishingWelcome.set(false);
    }
  });
  const issue = () => {
    if (failure()) return failure();
    const errors = history.failed();
    if (errors.size === 1) return [...errors.values()][0];
    return errors.size > 0 ? tn("welcome.unfinished", errors.size) : null;
  };
  const startLabel = () => {
    if (opening()) return t("welcome.opening");
    if (finish.busy()) return history.progress() ? t("welcome.importing") : t("welcome.starting");
    if (canImport()) {
      if (history.failed().size) return t("welcome.retry");
      return reviewing ? tn("welcome.importProjects", history.selected().size) : tn("welcome.importAndStart", history.selected().size);
    }
    if (reviewing) return t("common.close");
    return ready() === 0 ? t("welcome.startWithout") : t("welcome.start");
  };
  return (
    <View testID="welcome" class="h-full min-w-0 flex-1 flex-col bg-background">
      <NoticeHost />
      <TitleBar left right>
        <If when={from !== "first"}>
          <Button icon="arrow-left" label={reviewing ? t("settings.page.projects") : t("settings.page.about")}
            disabled={finish.busy()} onPress={back} testID="welcome-back" />
        </If>
        <View class="flex-1" />
        <If when={!reviewing}>
          <Select label={t("settings.language")} testID="welcome-language" options={localeOptions()} value={localeChoice()}
            disabled={finish.busy()} onChange={(value) => persist(chooseLocale(value))} />
        </If>
      </TitleBar>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="items-center pb-6">
        <View class="w-full max-w-160 gap-6" classList={{ "px-4 pt-3": isNarrow(), "px-6 pt-6": !isNarrow() }}>
          <View class="flex-row items-center gap-3">
            <AppMark />
            <View class="min-w-0 flex-1 gap-1">
              <Txt size="hero" weight="medium" testID="welcome-headline">{reviewing ? t("welcome.history") : t("welcome.intro")}</Txt>
              <Txt tone="3">{reviewing ? environmentName(environmentOf(envId), envId) : hint()}</Txt>
            </View>
          </View>
          <If when={!reviewing}>
            <View class="flex-row items-center justify-between gap-3">
              <Txt tone="2" shrink>{t("machines.haveLink")}</Txt>
              <Button variant="outline" icon="laptop" label={t("machines.join")} onPress={openPairDialog} disabled={finish.busy()} testID="welcome-join-computer" />
            </View>
            <Agents />
          </If>
          <If when={projects()}><Projects history={history} busy={finish.busy()} /></If>
        </View>
      </Scroll>
      <View class="w-full shrink-0 items-center border-t border-line-1">
        <View class="w-full max-w-160 gap-2 py-3" classList={{ "px-4": isNarrow(), "px-6": !isNarrow() }}>
          <If when={issue() || history.progress()}>
            <StatusLine status={errorStatus(issue(), { testID: "welcome-import-error" })} hint={history.progress()} multiline />
          </If>
          <View class="flex-row flex-wrap items-center justify-end gap-2">
            <If when={history.failed().size > 0} else={
              <If when={!reviewing}>
                <Button icon="laptop" label={t("machines.add")} disabled={finish.busy()} testID="welcome-add-machine" onPress={openAddMachine} />
              </If>
            }>
              <Button label={t("welcome.later")} disabled={finish.busy()} testID="welcome-later" onPress={() => void finish(true)} />
            </If>
            <Button variant="solid" label={startLabel()} busy={finish.busy()} disabled={finish.busy() || history.find.busy()}
              onPress={() => void finish()} testID="welcome-start" />
          </View>
        </View>
      </View>
    </View>
  );
}
