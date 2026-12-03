import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  agentSettings,
  agents,
  ensureScratchProject,
  environmentOf,
  LOCAL,
  NO_WORKSPACE,
  preferredProject,
  scratchProject,
  setPreferredProject,
  settings,
  startThread,
  source,
  workspaces,
  type AgentView,
  type PermissionMode,
  type ProjectView,
} from "../../store/client";
import type { IconName } from "../../ui/icons";
import { ListItem } from "../../ui/ListItem";
import { composerInset } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { ComposerBar } from "../composer/ComposerBar";
import { connectionDetail } from "../composer/EnvBar";
import { supportedMode } from "../composer/permission";
import { ModelPicker } from "../composer/ModelPicker";
import { report, reportAsync } from "../shell/feedback";
import { MainTitleBar } from "../shell/Chrome";
import { EnvIndicator } from "../shell/EnvIndicator";
import { shortPath } from "../shell/names";
import { pickProject } from "./actions";

const draft = signal("");
const modeChoice = signal<PermissionMode | null>(null);
const modelChoice = signal<{ agentId: string; model: string; effort: string } | null>(null);
const planChoice = signal(false);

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

function noWorkspace(): boolean {
  const preferred = preferredProject();
  if (preferred === NO_WORKSPACE || (preferred !== null && preferred === scratchProject()?.projectId)) return true;
  return workspaces().length === 0;
}

function chosenProject(): ProjectView | undefined {
  if (noWorkspace()) return scratchProject();
  const list = workspaces();
  return list.find((project) => project.projectId === preferredProject()) ?? list[0];
}

function chooseNoWorkspace() {
  setPreferredProject(NO_WORKSPACE);
  reportAsync(ensureScratchProject());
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

function WorkspaceMenu() {
  return (
    <Menu
      testID="new-project-menu"
      label={t("new.project")}
      align="start"
      placement="bottom"
      trigger={
        <MenuTrigger
          variant="inline"
          testID="new-project-menu"
          leading={
            <View class="shrink-0 pl-[5px]">
              <EnvIndicator envId={LOCAL} />
            </View>
          }
          label={noWorkspace() ? t("new.noWorkspace") : (chosenProject()?.name ?? t("new.project"))}
          detail={environmentOf(LOCAL)?.connection === "online" ? undefined : connectionDetail(environmentOf(LOCAL))}
          detailTone="warning"
        />
      }
    >
      <MenuNote text={t("new.project")} />
      <MenuItem
        testID="new-no-workspace"
        checkable
        checked={noWorkspace()}
        label={t("new.noWorkspace")}
        description={t("new.noWorkspaceHint")}
        disabled={source() !== "live"}
        onSelect={chooseNoWorkspace}
      />
      <Each of={workspaces()} key={(project) => project.projectId}>
        {(project) => (
          <MenuItem
            checkable
            checked={!noWorkspace() && chosenProject()?.projectId === project().projectId}
            label={project().name}
            description={shortPath(project().workspaceRoot)}
            onSelect={() => setPreferredProject(project().projectId)}
          />
        )}
      </Each>
      <MenuItem testID="new-add-project" icon="workspace-add" disabled={source() !== "live"} label={t("new.addProject")} onSelect={pickProject} />
      <MenuSeparator />
      <MenuNote text={t("envbar.runOn")} />
      <MenuItem checkable checked leading={<EnvIndicator envId={LOCAL} />} label={t("env.local")} description={connectionDetail(environmentOf(LOCAL))} />
    </Menu>
  );
}

function Starters(props: { onPick: (prompt: string) => void }) {
  return (
    <View testID="new-starters" class="absolute left-0 right-0 top-full px-1 pt-4">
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

function Compose() {
  const sending = signal(false);
  const insertion = signal<{ id: number; text: string } | undefined>(undefined);
  const ready = () => source() === "live" && draft().trim().length > 0 && (noWorkspace() || chosenProject() !== undefined) && chosenAgent() !== undefined && !sending();
  const target = async (): Promise<string | undefined> => {
    if (!noWorkspace()) return chosenProject()?.projectId;
    const existing = scratchProject()?.projectId;
    if (existing) return existing;
    const ensured = await ensureScratchProject();
    if (!ensured.ok) report(ensured);
    return ensured.ok ? (ensured.id ?? undefined) : undefined;
  };
  const submit = async () => {
    if (!ready()) return;
    const agent = chosenAgent();
    if (!agent) return;
    sending.set(true);
    try {
      const projectId = await target();
      if (!projectId) return;
      const { model, effort } = chosenModel(agent);
      const plan = planChoice() && agent.capabilities.plan;
      const result = await startThread({ projectId, agentId: agent.agentId, mode: chosenMode(), model, effort, plan }, draft());
      if (result.ok) {
        draft.set("");
        planChoice.set(false);
      }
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
      <View class="pb-3 pl-[15px]">
        <Txt testID="new-title" size="heading" weight="semibold">
          {t("new.title")}
        </Txt>
      </View>
      <ComposerBar
        project={chosenProject()}
        files={!noWorkspace()}
        agentId={chosenAgent()?.agentId}
        planID="new-plan-mode"
        plan={chosenAgent()?.capabilities.plan ? { active: planChoice(), onChange: (plan) => planChoice.set(plan) } : undefined}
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
      <View testID="new-status-line" class="h-6 flex-row items-center" style={{ paddingHorizontal: composerInset }}>
        <WorkspaceMenu />
      </View>
      <If when={draft().length === 0 && !noWorkspace()}>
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
          <Compose />
        </View>
      </View>
    </>
  );
}
