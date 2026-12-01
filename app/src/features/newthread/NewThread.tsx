import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  agentSettings,
  agents,
  localEnvironment,
  preferredProject,
  projects,
  setPreferredProject,
  settings,
  startThread,
  type AgentView,
  type ProjectView,
} from "../../store/client";
import { Button } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { EffortMenu, permissionHint, permissionLabel, permissionModes, report } from "../composer/Composer";
import { effortsFor, modelName, visibleModels } from "../settings/common";
import { prefs } from "../settings/prefs";
import { StatusLine } from "../composer/StatusLine";
import { setDrawerOpen } from "../shell/state";
import { environmentName } from "../sidebar/Sidebar";
import { pickProject } from "./actions";

const draft = signal("");
const agentChoice = signal<string | null>(null);
const modeChoice = signal<string | null>(null);
const modelChoice = signal<{ agentId: string; model: string; effort: string } | null>(null);

function chosenMode(): string {
  return modeChoice() ?? settings().defaultPermission;
}

function chosenModel(agent: AgentView | undefined): { model: string; effort: string } {
  if (!agent) return { model: "", effort: "" };
  const picked = modelChoice();
  if (picked && picked.agentId === agent.agentId) return { model: picked.model, effort: picked.effort };
  const config = agentSettings(agent.agentId);
  return { model: config.defaultModel, effort: config.defaultEffort };
}

function chosenProject(): ProjectView | undefined {
  const list = projects();
  return list.find((project) => project.projectId === preferredProject()) ?? list[0];
}

function chosenAgent(): AgentView | undefined {
  const ready = agents().filter((agent) => agent.available);
  const preferred = [agentChoice(), chosenProject()?.defaultAgentId, settings().defaultAgentId];
  for (const id of preferred) {
    const match = id ? ready.find((agent) => agent.agentId === id) : undefined;
    if (match) return match;
  }
  return ready[0];
}

function ProjectMenu() {
  return (
    <Menu
      testID="new-project-menu"
      label={t("new.project")}
      trigger={<MenuTrigger testID="new-project-menu" label={chosenProject()?.name ?? t("new.project")} />}
    >
      <Each of={projects()} key={(project) => project.projectId}>
        {(project) => (
          <MenuItem
            checkable
            checked={chosenProject()?.projectId === project().projectId}
            label={project().name}
            description={project().workspaceRoot}
            onSelect={() => setPreferredProject(project().projectId)}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuItem testID="new-add-project" label={t("new.addProject")} onSelect={pickProject} />
    </Menu>
  );
}

function agentNote(agent: AgentView): string {
  switch (agent.status) {
    case "disabled":
      return t("settings.status.disabled");
    case "ready":
      return agent.version ? `${agent.agentId} ${agent.version}` : agent.agentId;
    case "checking":
      return t("new.agentChecking");
    case "unauthenticated":
      return t("new.agentSignedOut");
    default:
      return t("new.agentMissing");
  }
}

function AgentMenu() {
  return (
    <Menu
      testID="new-agent-menu"
      label={t("composer.agent")}
      align="end"
      placement="top"
      trigger={<MenuTrigger testID="new-agent-menu" label={chosenAgent()?.name ?? t("new.noAgents")} />}
    >
      <Each of={agents().filter((agent) => agent.enabled)} key={(agent) => agent.agentId}>
        {(agent) => (
          <MenuItem
            testID={`new-agent-${agent().agentId}`}
            checkable
            checked={chosenAgent()?.agentId === agent().agentId}
            disabled={!agent().available}
            label={agent().name}
            description={agentNote(agent())}
            onSelect={() => agentChoice.set(agent().agentId)}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuNote text={t("new.agentNote")} />
    </Menu>
  );
}

function ModelMenu() {
  const agent = () => chosenAgent();
  const current = () => chosenModel(agent());
  const choose = (model: string, effort: string) => {
    const id = agent()?.agentId;
    if (!id) return;
    const allowed = effortsFor(agent(), model);
    modelChoice.set({ agentId: id, model, effort: effort && allowed.includes(effort) ? effort : "" });
  };
  return (
    <>
      <If when={(agent()?.models.length ?? 0) > 0}>
        <Menu
          testID="new-model-menu"
          label={t("settings.model.default")}
          align="end"
          placement="top"
          trigger={
            <MenuTrigger
              testID="new-model-menu"
              label={current().model ? modelName(agent(), current().model) : t("settings.model.agentDefault")}
            />
          }
        >
          <MenuItem checkable checked={!current().model} label={t("settings.model.agentDefault")} onSelect={() => choose("", current().effort)} />
          <Each of={visibleModels(agent())} key={(entry) => entry.modelId}>
            {(entry) => (
              <MenuItem
                testID={`new-model-${entry().modelId}`}
                checkable
                checked={current().model === entry().modelId}
                label={entry().name}
                onSelect={() => choose(entry().modelId, current().effort)}
              />
            )}
          </Each>
        </Menu>
      </If>
      <EffortMenu
        testID="new-effort-menu"
        efforts={effortsFor(agent(), current().model)}
        effort={current().effort}
        onChoose={(effort) => choose(current().model, effort)}
      />
    </>
  );
}

function ModeMenu() {
  return (
    <Menu
      testID="new-permission-menu"
      label={t("composer.permission")}
      align="end"
      placement="top"
      width="wide"
      trigger={<MenuTrigger testID="new-permission-menu" label={permissionLabel(chosenMode())} />}
    >
      <Each of={[...permissionModes]}>
        {(option) => (
          <MenuItem
            checkable
            checked={chosenMode() === option()}
            label={permissionLabel(option())}
            description={permissionHint(option())}
            onSelect={() => modeChoice.set(option())}
          />
        )}
      </Each>
    </Menu>
  );
}

function Empty() {
  return (
    <View testID="new-empty" class="items-center gap-3 px-4">
      <Txt size="title" weight="semibold">
        {t("new.emptyTitle")}
      </Txt>
      <Txt tone="3">{t("new.emptyHint")}</Txt>
      <Button variant="solid" icon="plus" label={t("new.addProject")} onPress={pickProject} testID="new-empty-add" />
    </View>
  );
}

function Compose() {
  const composing = signal(false);
  const sending = signal(false);
  const ready = () => draft().trim().length > 0 && chosenProject() !== undefined && chosenAgent() !== undefined && !sending();
  const submit = async () => {
    if (composing() || !ready()) return;
    const project = chosenProject();
    const agent = chosenAgent();
    if (!project || !agent) return;
    sending.set(true);
    try {
      const { model, effort } = chosenModel(agent);
      const result = await startThread({ projectId: project.projectId, agentId: agent.agentId, mode: chosenMode(), model, effort }, draft());
      if (result.ok) draft.set("");
      else report(result);
    } catch {
      report({ ok: false });
    } finally {
      sending.set(false);
    }
  };
  return (
    <View class="w-full gap-2">
      <View class="flex-row items-center gap-1 px-1">
        <ProjectMenu />
        <Txt tone="4" lines={1} shrink>
          {environmentName(localEnvironment())}
        </Txt>
      </View>
      <Frame kind="composer">
        <Input
          testID="new-input"
          value={draft()}
          placeholder={t("new.placeholder")}
          onChange={(value) => draft.set(value)}
          onSubmit={() => void submit()}
          sendKey={prefs().sendKey}
          onComposingChange={(active) => composing.set(active)}
        />
        <View class="flex-row items-center gap-0.5 pt-1">
          <View class="flex-1" />
          <ModeMenu />
          <ModelMenu />
          <AgentMenu />
          <View class="ml-1">
            <IconButton
              icon="arrow-up"
              variant="solid"
              label={t("composer.send")}
              disabled={!ready()}
              onPress={() => void submit()}
              testID="new-send"
            />
          </View>
        </View>
      </Frame>
      <StatusLine />
    </View>
  );
}

export function NewThread() {
  return (
    <View testID="new-thread" class="h-full min-w-0 flex-1 flex-col bg-background">
      <TitleBar>
        <If when={isNarrow()}>
          <IconButton icon="menu" iconSize={18} label={t("top.openSidebar")} onPress={() => setDrawerOpen(true)} testID="open-drawer" />
        </If>
        <Txt tone="2" lines={1}>
          {t("nav.newChat")}
        </Txt>
      </TitleBar>
      <View class="flex-1 items-center justify-center pb-16" classList={{ "px-[22px]": !isNarrow(), "px-3": isNarrow() }}>
        <View class="w-full max-w-[748px]">
          <If when={projects().length > 0} else={<Empty />}>
            <Compose />
          </If>
        </View>
      </View>
    </View>
  );
}
