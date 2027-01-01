import { batch, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { reportAsync } from "../../shared/feedback";
import { environmentName, shortPath } from "../../shared/names";
import { renamed } from "../../shared/rename";
import { environmentOf, isOnline, isScratch, projectOf, settingsIn, threadKey } from "../../store/session";
import { threadModel } from "../../store/models";
import { renameThread, updatePermission, updateThreadModel } from "../../store/threads";
import type { ActionResult, ModelSelectionView, PermissionMode, ThreadView, WorkRow } from "../../store/types";
import { supportsProjectOpening, supportsWorkModels, updateWorkstream, workstreamBook, writeBrief } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { scrollbarTheme } from "../../ui/scrollbar";
import { Select } from "../../ui/Select";
import { SettingRow, SettingRows } from "../../ui/Setting";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { permissionHint, permissionLabel, permissionModes } from "../composer/permission";
import { chooseModel, pendingModel } from "../composer/pickerState";
import { openLink } from "../thread/open";
import { mainScope } from "../thread/scope";
import { setLook } from "./actions";
import { LookButton } from "./LookPicker";
import { ModelField } from "./ModelField";
import { Empty, PaneScroll, Waiting } from "./parts";
import { Stage } from "./Stage";
import { startTalk } from "./talk";
import { workDefault, workHint, workRows, workTitle } from "./work";

const LIMITS = [1, 2, 3, 4, 6, 8, 12];
const BRIEF_CHARS = 16_000;

export function PageScroll(props: { children: JSX.Element }) {
  return <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-2 pb-4 pt-1">{props.children}</Scroll>;
}

export function GeneralPage(props: { project: ThreadView }) {
  const stream = () => props.project.workstream;
  const online = () => isOnline(props.project.envId);
  const scope = { thread: () => props.project, queued: () => (mainScope.threadId() === props.project.threadId ? mainScope.queued() : []) };
  const own = () => pendingModel(scope) ?? threadModel(props.project);
  const change = (patch: Parameters<typeof updateWorkstream>[1]) => reportAsync(updateWorkstream(props.project, patch));
  const unsetWork = (row: WorkRow) => {
    if (row !== "stronger" && stream()?.childModel) return t("work.likeChats");
    return settingsIn(props.project.envId).workModels.some((set) => set.row === row) ? t("work.machineDefault") : workDefault(row);
  };
  const chooseOwn = (choice: ModelSelectionView) => {
    if (choice.agentId !== props.project.agentId) return chooseModel(scope, choice);
    chooseModel(scope);
    return reportAsync(updateThreadModel(props.project, choice));
  };
  const refusedGoal = signal<string | null>(null);
  const saveGoal = async (goal: string) => {
    refusedGoal.set(null);
    const result = await updateWorkstream(props.project, { goal });
    if (!result.ok) refusedGoal.set(goal);
    return result;
  };
  const allow = (mode: PermissionMode) => {
    const before = stream()?.childPermission;
    const own = updatePermission(props.project.envId, props.project.threadId, mode);
    const chats = updateWorkstream(props.project, { childPermission: mode });
    void reportAsync(Promise.all([own, chats]).then(([first, second]) => {
      if (first.ok) return second;
      if (second.ok && before) void updateWorkstream(props.project, { childPermission: before });
      return first;
    }));
  };
  return (
    <PageScroll>
      <SettingRows>
        <SettingRow title={t("workstream.nameAndIcon")}>
          <LookButton framed look={stream() ?? {}} testID="project-settings-look" onChange={(look) => void setLook(props.project, look)} />
          <TextField testID="project-settings-name" label={t("workstream.name")} placeholder={t("workstream.namePlaceholder")} value={props.project.title} disabled={!online()} width="medium"
            onCommit={(value) => {
              const title = renamed(value, props.project.title);
              if (title) void reportAsync(renameThread(props.project, title));
            }} />
        </SettingRow>
        <If when={supportsProjectOpening(props.project.envId)}>
          <SettingRow title={t("workstream.goal")} description={t("workstream.goalHint")} body={
            <View class="flex-row">
              <TextField testID="project-goal-field" label={t("workstream.goal")} placeholder={t("workstream.goalPlaceholder")} value={stream()?.goal ?? ""} unsaved={refusedGoal()} disabled={!online()} width="full"
                onCommit={(text) => void reportAsync(saveGoal(text))} />
            </View>
          } />
        </If>
        <SettingRow reserve title={t("workstream.model")}><ModelField envId={props.project.envId} model={own()} align="end" testID="project-model" onChoose={chooseOwn} /></SettingRow>
        <SettingRow reserve title={t("workstream.childModel")}>
          <ModelField envId={props.project.envId} model={stream()?.childModel ?? undefined} suggested={own()} unset={t("workstream.anyModel")} clearLabel={t("workstream.anyModel")} align="end" testID="project-child-model"
            onChoose={(childModel) => change({ childModel })} onClear={() => void change({ inheritModel: true })} />
        </SettingRow>
        <If when={supportsWorkModels(props.project.envId)}>
          <Each of={workRows} key={(row) => row}>
            {(row) => (
              <SettingRow reserve title={workTitle(row())} description={workHint(row())}>
                <ModelField envId={props.project.envId} model={stream()?.workModels.find((set) => set.row === row())?.model ?? undefined} suggested={own()} unset={unsetWork(row())} clearLabel={t("work.useDefault")} align="end" testID={`project-work-${row()}`}
                  onChoose={(model) => change({ workModel: { row: row(), model } })} onClear={() => void change({ workModel: { row: row() } })} />
              </SettingRow>
            )}
          </Each>
        </If>
        <SettingRow reserve title={t("workstream.fallback")} description={t("workstream.fallbackHint")}>
          <ModelField envId={props.project.envId} model={stream()?.fallbackModel ?? undefined} suggested={own()} unset={t("workstream.noFallback")} clearLabel={t("workstream.noFallback")} align="end" testID="project-fallback-model"
            onChoose={(fallbackModel) => change({ fallbackModel })} onClear={() => void change({ noFallback: true })} />
        </SettingRow>
        <SettingRow title={t("workstream.permission")}>
          <Select testID="project-permission" label={t("workstream.permission")} disabled={!online()} value={stream()?.childPermission ?? "approvalRequired"}
            options={permissionModes.map((mode) => ({ value: mode, label: permissionLabel(mode), description: permissionHint(mode) }))} onChange={allow} />
        </SettingRow>
        <SettingRow title={t("workstream.limit")}>
          <Select testID="project-limit" label={t("workstream.limit")} disabled={!online()} value={String(stream()?.childLimit ?? 3)}
            options={LIMITS.map((count) => ({ value: String(count), label: t("workstream.limitCount", { count }) }))} onChange={(count) => void change({ childLimit: Number(count) })} />
        </SettingRow>
      </SettingRows>
    </PageScroll>
  );
}

export function TextPage(props: { hint?: string; file: string; text: string; limit?: number; label: string; placeholder: string; disabled: boolean; testID: string; onCommit: (text: string) => Promise<ActionResult> }) {
  const draft = signal<string | null>(null);
  const sent = signal<string | null>(null);
  const refused = signal<string | null>(null);
  const text = () => sent() ?? props.text;
  const count = () => (draft() ?? refused() ?? text()).length;
  const over = () => props.limit !== undefined && count() > props.limit;
  const send = async (typed: string) => {
    batch(() => { sent.set(typed); refused.set(null); });
    const result = await props.onCommit(typed);
    if (sent() === typed) batch(() => { sent.set(null); refused.set(result.ok ? null : typed); });
    return result;
  };
  return (
    <View class="min-h-0 flex-1 gap-2.5 px-5 pb-4 pt-3.5">
      <If when={props.hint}>{(hint) => <Txt tone="3">{hint()}</Txt>}</If>
      <View class="min-h-0 flex-1 flex-row">
        <TextField multiline tall width="full" value={text()} unsaved={refused()} label={props.label} placeholder={props.placeholder} disabled={props.disabled} testID={props.testID}
          onDraft={(typed) => draft.set(typed)} onCommit={(typed) => { if (!over()) void reportAsync(send(typed)); }} />
      </View>
      <View class="flex-row items-center">
        <Txt size="small" tone="4" grow lines={1}>{props.file}</Txt>
        <If when={props.limit}>{(limit) => <Txt size="small" tabular tone={over() ? "destructive" : "4"}>{t("workstream.characters", { count: count().toLocaleString("en-US"), limit: limit().toLocaleString("en-US") })}</Txt>}</If>
      </View>
    </View>
  );
}

export function BriefPage(props: { project: ThreadView }) {
  const book = workstreamBook(() => props.project);
  return (
    <Waiting loaded={book().contentsLoaded} error={book().error}>
      <TextPage hint={t("workstream.briefHint")} file="AGENTS.md" text={book().brief} limit={BRIEF_CHARS} label={t("workstream.page.brief")} placeholder={t("workstream.briefPlaceholder")}
        disabled={!isOnline(props.project.envId)} testID="project-brief" onCommit={(text) => writeBrief(props.project, text)} />
    </Waiting>
  );
}

export function BriefView(props: { project: ThreadView }) {
  const book = workstreamBook(() => props.project);
  const editing = signal(false);
  return (
    <Stage project={props.project} testID="project-brief-page" title={t("workstream.page.brief")} icon={<Icon name="details" tone="2" />} actions={<>
      <Button icon="chat" quiet="3" label={t("talk.change")} testID="brief-talk" onPress={() => startTalk(props.project, "brief")} />
      <IconButton icon="rename" label={t("edit.message")} tip selected={editing()} testID="brief-edit" onPress={() => editing.update((on) => !on)} />
    </>}>
      <If when={!editing()} else={<View class="min-h-0 w-full max-w-155 flex-1 self-center"><BriefPage project={props.project} /></View>}>
        <PaneScroll project={props.project} class="px-4 pb-8 pt-4">
          <Waiting loaded={book().contentsLoaded} error={book().error}>
            <If when={book().brief.trim()} else={<Empty title={t("workstream.briefEmpty")} text={t("workstream.briefEmptyHint")} testID="project-brief-empty" />}>
              {(text) => <View testID="project-brief-text"><Markdown text={text()} onLinkPress={(url, modifiers) => openLink(url, modifiers, props.project)} /></View>}
            </If>
          </Waiting>
        </PaneScroll>
      </If>
    </Stage>
  );
}

export function RepositoriesPage(props: { project: ThreadView }) {
  const place = () => {
    const project = projectOf(props.project);
    return project && !isScratch(project) ? project : undefined;
  };
  return (
    <PageScroll>
      <View class="px-3 pb-1 pt-2.5"><Txt tone="3">{place() ? t("workstream.repositoriesHint") : t("workstream.noRepository")}</Txt></View>
      <If when={place()}>
        {(project) => (
          <SettingRow testID={`project-repository-${threadKey(props.project)}`} title={project().name} description={shortPath(project().workspaceRoot)} leading={<Icon name="folder" size={16} tone="3" />}>
            <Txt size="small" tone="3">{environmentName(environmentOf(project().envId), project().envId)}</Txt>
          </SettingRow>
        )}
      </If>
    </PageScroll>
  );
}
