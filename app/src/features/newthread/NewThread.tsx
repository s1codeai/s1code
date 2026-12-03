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
import type { IconName } from "../../ui/icons";
import { ListItem } from "../../ui/ListItem";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { ComposerBar } from "../composer/ComposerBar";
import { EnvMenu } from "../composer/EnvBar";
import { supportedMode } from "../composer/permission";
import { ModelPicker } from "../composer/ModelPicker";
import { report } from "../shell/feedback";
import { MainTitleBar } from "../shell/Chrome";
import { pickProject } from "./actions";

const draft = signal("");
const modeChoice = signal<PermissionMode | null>(null);
const modelChoice = signal<{ agentId: string; model: string; effort: string } | null>(null);

const starters: { id: string; icon: IconName; label: () => string; prompt: () => string }[] = [
  { id: "explain", icon: "search", label: () => t("new.starter.explain"), prompt: () => t("new.starter.explainPrompt") },
  { id: "review", icon: "diff", label: () => t("new.starter.review"), prompt: () => t("new.starter.reviewPrompt") },
  { id: "tests", icon: "check-circle", label: () => t("new.starter.tests"), prompt: () => t("new.starter.testsPrompt") },
];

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
  const preferred = [modelChoice()?.agentId, chosenProject()?.defaultAgentId, settings().defaultAgentId];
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

function Starters(props: { onPick: (prompt: string) => void }) {
  return (
    <View testID="new-starters" class="absolute left-0 right-0 top-full px-1 pt-3">
      <Each of={starters} key={(starter) => starter.id}>
        {(starter) => (
          <ListItem
            testID={"new-starter-" + starter().id}
            icon={starter().icon}
            label={starter().label()}
            onPress={() => props.onPick(starter().prompt())}
          />
        )}
      </Each>
    </View>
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
  const sending = signal(false);
  const insertion = signal<{ id: number; text: string } | undefined>(undefined);
  const ready = () => source() === "live" && draft().trim().length > 0 && chosenProject() !== undefined && chosenAgent() !== undefined && !sending();
  const submit = async () => {
    if (!ready()) return;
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
  const choose = (agentId: string, model: string, effort: string) => {
    modelChoice.set({ agentId, model, effort });
  };
  return (
    <View class="relative w-full gap-2">
      <View class="pb-2 pl-[15px]">
        <Txt testID="new-title" size="heading" weight="semibold">
          {t("new.title")}
        </Txt>
      </View>
      <View class="flex-row items-center gap-0.5 pl-[5px]">
        <ProjectMenu />
        <EnvMenu testID="new-env-menu" placement="bottom" />
      </View>
      <ComposerBar
        project={chosenProject()}
        inputID="new-input"
        barID="new-composer-bar"
        plusID="new-plus-menu"
        sendID="new-send"
        attachments={chosenAgent()?.capabilities.attachments === true}
        draft={draft()}
        placeholder={t("new.placeholder")}
        autoFocus
        roomy
        insertion={insertion()}
        disabled={!ready()}
        onChange={(value) => draft.set(value)}
        onSend={() => void submit()}
        picker={(open) => (
          <ModelPicker
            open={open}
            catalog={agents()}
            testID="new-agent-menu"
            agentId={chosenAgent()?.agentId}
            model={chosenModel(chosenAgent()).model}
            effort={chosenModel(chosenAgent()).effort}
            permission={chosenMode()}
            onChoose={choose}
            onPermission={(mode) => modeChoice.set(mode)}
          />
        )}
      />
      <If when={draft().length === 0}>
        <Starters onPick={(text) => insertion.set({ id: (insertion()?.id ?? 0) + 1, text })} />
      </If>
    </View>
  );
}

export function NewThread(props: { gutter: number }) {
  return (
    <>
      <MainTitleBar />
      <View class="flex-1 items-center justify-center pb-28" style={{ paddingHorizontal: props.gutter }}>
        <View class="w-full max-w-[640px]">
          <If when={projects().length > 0} else={<Empty />}>
            <Compose />
          </If>
        </View>
      </View>
    </>
  );
}
