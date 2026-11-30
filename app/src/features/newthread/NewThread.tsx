import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  agents,
  localEnvironment,
  preferredProject,
  projects,
  setPreferredProject,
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
import { permissionHint, permissionLabel, permissionModes, report } from "../composer/Composer";
import { StatusLine } from "../composer/StatusLine";
import { setDrawerOpen } from "../shell/state";
import { environmentName } from "../sidebar/Sidebar";
import { pickProject } from "./actions";

const draft = signal("");
const agentChoice = signal<string | null>(null);
const modeChoice = signal<string>("approval-required");

function chosenProject(): ProjectView | undefined {
  const list = projects();
  return list.find((project) => project.projectId === preferredProject()) ?? list[0];
}

function chosenAgent(): AgentView | undefined {
  const ready = agents().filter((agent) => agent.available);
  return ready.find((agent) => agent.agentId === agentChoice()) ?? ready[0];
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
      <Each of={agents()} key={(agent) => agent.agentId}>
        {(agent) => (
          <MenuItem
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

function ModeMenu() {
  return (
    <Menu
      testID="new-permission-menu"
      label={t("composer.permission")}
      align="end"
      placement="top"
      width="wide"
      trigger={<MenuTrigger testID="new-permission-menu" label={permissionLabel(modeChoice())} />}
    >
      <Each of={[...permissionModes]}>
        {(option) => (
          <MenuItem
            checkable
            checked={modeChoice() === option()}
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
      const result = await startThread(project.projectId, agent.agentId, modeChoice(), draft());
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
          onComposingChange={(active) => composing.set(active)}
        />
        <View class="flex-row items-center gap-0.5 pt-1">
          <View class="flex-1" />
          <ModeMenu />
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
          {t("nav.newThread")}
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
