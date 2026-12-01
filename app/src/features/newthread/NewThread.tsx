import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  agentSettings,
  agents,
  preferredProject,
  projects,
  setPreferredProject,
  settings,
  startThread,
  type AgentView,
  type ProjectView,
} from "../../store/client";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { gutter, isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { PlusButton, report, SendButton } from "../composer/Composer";
import { EnvMenu } from "../composer/EnvBar";
import { ModelPicker } from "../composer/ModelPicker";
import { effortsFor } from "../settings/common";
import { prefs } from "../settings/prefs";
import { setDrawerOpen } from "../shell/state";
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
  const choose = (model: string, effort: string) => {
    const agent = chosenAgent();
    if (!agent) return;
    const allowed = effortsFor(agent, model);
    modelChoice.set({ agentId: agent.agentId, model, effort: effort && allowed.includes(effort) ? effort : "" });
  };
  return (
    <View class="w-full gap-2">
      <View class="flex-row items-center gap-0.5 pl-[5px]">
        <ProjectMenu />
        <EnvMenu testID="new-env-menu" placement="bottom" />
      </View>
      <View class="w-full rounded-(--radius-input) border border-line-2 bg-raised px-[7px] pt-2.5 pb-[7px]">
        <Input
          testID="new-input"
          variant="box"
          autoFocus
          value={draft()}
          placeholder={t("new.placeholder")}
          onChange={(value) => draft.set(value)}
          onSubmit={() => void submit()}
          sendKey={prefs().sendKey}
          onComposingChange={(active) => composing.set(active)}
        />
        <View class="flex-row items-center gap-1 pt-1.5">
          <PlusButton testID="new-plus-menu" />
          <View class="flex-1" />
          <ModelPicker
            testID="new-agent-menu"
            agentId={chosenAgent()?.agentId}
            model={chosenModel(chosenAgent()).model}
            effort={chosenModel(chosenAgent()).effort}
            permission={chosenMode()}
            agentLocked={false}
            onAgent={(id) => agentChoice.set(id)}
            onModel={choose}
            onPermission={(mode) => modeChoice.set(mode)}
          />
          <SendButton busy={false} disabled={!ready()} testID="new-send" onSend={() => void submit()} />
        </View>
      </View>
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
      </TitleBar>
      <View class="flex-1 items-center justify-center pb-12" style={{ paddingHorizontal: gutter() }}>
        <View class="w-full max-w-[640px]">
          <If when={projects().length > 0} else={<Empty />}>
            <Compose />
          </If>
        </View>
      </View>
    </View>
  );
}
