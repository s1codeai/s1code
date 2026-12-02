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
  source,
  type AgentView,
  type PermissionMode,
  type ProjectView,
} from "../../store/client";
import { Button } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { Input } from "../../ui/Input";
import { gutter } from "../../ui/layout";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { PlusButton, SendButton } from "../composer/Composer";
import { EnvMenu } from "../composer/EnvBar";
import { supportedMode } from "../composer/permission";
import { ModelPicker } from "../composer/ModelPicker";
import { clampEffort } from "../settings/common";
import { prefs } from "../settings/prefs";
import { report } from "../shell/feedback";
import { MainBarLead } from "../shell/Chrome";
import { pickProject } from "./actions";

const draft = signal("");
const agentChoice = signal<string | null>(null);
const modeChoice = signal<PermissionMode | null>(null);
const modelChoice = signal<{ agentId: string; model: string; effort: string } | null>(null);

const planChoice = signal(false);

function chosenMode(): PermissionMode {
  return supportedMode(chosenAgent()?.capabilities.permissionModes ?? [], modeChoice() ?? settings().defaultPermission);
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
      <MenuItem testID="new-add-project" disabled={source() !== "live"} label={t("new.addProject")} onSelect={pickProject} />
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
      <Button variant="solid" icon="plus" disabled={source() !== "live"} label={t("new.addProject")} onPress={pickProject} testID="new-empty-add" />
    </View>
  );
}

function Compose() {
  const composing = signal(false);
  const sending = signal(false);
  const ready = () => source() === "live" && draft().trim().length > 0 && chosenProject() !== undefined && chosenAgent() !== undefined && !sending();
  const submit = async () => {
    if (composing() || !ready()) return;
    const project = chosenProject();
    const agent = chosenAgent();
    if (!project || !agent) return;
    sending.set(true);
    try {
      const { model, effort } = chosenModel(agent);
      const result = await startThread({ plan: agent.capabilities.plan && planChoice(), projectId: project.projectId, agentId: agent.agentId, mode: chosenMode(), model, effort }, draft());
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
    modelChoice.set({ agentId: agent.agentId, model, effort: clampEffort(agent, model, effort) });
  };
  return (
    <View class="w-full gap-2">
      <View class="flex-row items-center gap-0.5 pl-[5px]">
        <ProjectMenu />
        <EnvMenu testID="new-env-menu" placement="bottom" />
      </View>
      <Frame kind="composer-box">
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
        <View class="flex-row items-center gap-1 pt-2">
          <If when={chosenAgent()?.capabilities.attachments}><PlusButton testID="new-plus-menu" /></If>
          <View class="flex-1" />
          <ModelPicker
            testID="new-agent-menu"
            agentId={chosenAgent()?.agentId}
            model={chosenModel(chosenAgent()).model}
            effort={chosenModel(chosenAgent()).effort}
            plan={planChoice()}
            onPlan={(plan) => planChoice.set(plan)}
            permission={chosenMode()}
            agentLocked={false}
            onAgent={(id) => agentChoice.set(id)}
            onModel={choose}
            onPermission={(mode) => modeChoice.set(mode)}
          />
          <SendButton busy={false} disabled={!ready()} testID="new-send" onSend={() => void submit()} />
        </View>
      </Frame>
    </View>
  );
}

export function NewThread() {
  return (
    <View testID="new-thread" class="h-full min-w-0 flex-1 flex-col bg-background">
      <TitleBar>
        <MainBarLead />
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
