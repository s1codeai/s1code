import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { setDrawerOpen } from "../../shared/dialogs";
import { failureText } from "../../shared/failures";
import { environmentName } from "../../shared/names";
import { newThreadSelection, openThread } from "../../store/selection";
import { allThreads, environmentOf, environments, hasPermission, isOnline, NO_WORKSPACE, workspacesIn } from "../../store/session";
import { launchKey } from "../../store/threads";
import type { ModelSelectionView, WorkstreamLookView } from "../../store/types";
import { createWorkstream, supportsWorkstreams, type WorkstreamHome } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { Dialog, DialogField } from "../../ui/Dialog";
import { Select, type SelectOption } from "../../ui/Select";
import { lookWith } from "../../ui/PickIcon";
import { errorStatus, StatusLine } from "../../ui/Status";
import { TextField } from "../../ui/TextField";
import { closeNewWorkstream, newWorkstreamHome } from "./actions";
import { guessPick, nextColor } from "./look";
import { LookButton } from "./LookPicker";
import { ModelField } from "./ModelField";

export function NewWorkstreamHost() {
  return <If when={newWorkstreamHome()}>{(home) => <NewWorkstream home={home()} />}</If>;
}

const homeId = ({ envId, projectId }: WorkstreamHome) => JSON.stringify([envId, projectId]);

function homes(): SelectOption[] {
  const machines = environments().filter((env) => isOnline(env.envId) && hasPermission(env.envId, "operate") && supportsWorkstreams(env.envId));
  const named = machines.length > 1;
  return machines.flatMap(({ envId }) => {
    const detail = named ? environmentName(environmentOf(envId), envId) : undefined;
    return [
      ...workspacesIn(envId).map((project) => ({ value: homeId(project), label: project.name, detail })),
      { value: homeId({ envId, projectId: NO_WORKSPACE }), label: t("workstream.noWorkspace"), detail },
    ];
  });
}

function NewWorkstream(props: { home: WorkstreamHome }) {
  const name = signal("");
  const goal = signal("");
  const model = signal<{ envId: string; selection: ModelSelectionView } | null>(null);
  const fallback = signal<{ envId: string; selection: ModelSelectionView } | null>(null);
  const chosen = signal<WorkstreamLookView | null>(null);
  const picked = signal<string | null>(null);
  const failure = signal<string | null>(null);
  let attempt: { request: string; commandId: string | undefined } | undefined;
  const color = nextColor(allThreads().map((thread) => thread.workstream?.color));
  const look = () => chosen() ?? lookWith(guessPick(name()), color);
  const options = homes();
  const place = () => picked() ?? homeId(props.home);
  const home = () => JSON.parse(place()) as [string, string];
  const envId = () => home()[0];
  const chosenModel = () => {
    const picked = model();
    return picked?.envId === envId() ? picked.selection : newThreadSelection(home()[1] === NO_WORKSPACE ? undefined : home()[1], envId());
  };
  const chosenFallback = () => {
    const picked = fallback();
    return picked?.envId === envId() ? picked.selection : undefined;
  };
  const ready = () => name().trim().length > 0 && !!chosenModel() && options.some((option) => option.value === place());
  const create = task(async () => {
    const selection = chosenModel();
    if (!ready() || !selection) return;
    failure.set(null);
    const [envId, projectId] = home();
    const title = name().trim();
    const start = { look: look(), goal: goal().trim() || undefined, fallbackModel: chosenFallback() };
    const request = JSON.stringify([envId, projectId, title, selection, start]);
    if (attempt?.request !== request) attempt = { request, commandId: launchKey(envId) };
    const created = await createWorkstream({ envId, projectId }, attempt.commandId, title, selection, start).catch(() => null);
    if (!created?.ok || !created.id) return failure.set(failureText(created?.code, created?.detail));
    closeNewWorkstream();
    setDrawerOpen(false);
    openThread(created.id, envId);
  });
  return (
    <Dialog open testID="new-workstream" title={t("workstream.new")} dismissLabel={t("common.cancel")} busy={create.busy()} sticky={name().trim().length > 0}
      onSubmit={() => void create()} onOpenChange={(open) => { if (!open) closeNewWorkstream(); }}
      status={failure() ? <StatusLine status={errorStatus(failure())} multiline /> : undefined}
      actions={<Button variant="solid" label={t("workstream.create")} busy={create.busy()} disabled={!ready() || create.busy()} testID="new-workstream-create" onPress={() => void create()} />}>
      <DialogField label={t("workstream.name")}>
        <LookButton framed look={look()} testID="new-workstream-look" onChange={(next) => chosen.set(next)} />
        <View class="min-w-0 flex-1">
          <TextField testID="new-workstream-name" label={t("workstream.name")} placeholder={t("workstream.namePlaceholder")} value={name()} width="full" autoFocus
            disabled={create.busy()} onEdit={(next) => name.set(next)} />
        </View>
      </DialogField>
      <DialogField label={t("workstream.goal")}>
        <TextField multiline short testID="new-workstream-goal" label={t("workstream.goal")} placeholder={t("workstream.goalPlaceholder")} value={goal()} width="full" disabled={create.busy()} onEdit={(next) => goal.set(next)} />
      </DialogField>
      <DialogField label={t("workstream.modelField")}>
        <ModelField envId={envId()} model={chosenModel()} align="start" testID="new-workstream-model" onChoose={(selection) => { model.set({ envId: envId(), selection }); }} />
      </DialogField>
      <DialogField label={t("workstream.fallback")} hint={t("workstream.fallbackHint")}>
        <ModelField envId={envId()} model={chosenFallback()} suggested={chosenModel()} unset={t("workstream.noFallback")} clearLabel={t("workstream.noFallback")} align="start" testID="new-workstream-fallback"
          onChoose={(selection) => { fallback.set({ envId: envId(), selection }); }} onClear={() => fallback.set(null)} />
      </DialogField>
      <DialogField label={t("workstream.workspace")}>
        <Select fill testID="new-workstream-workspace" label={t("workstream.workspace")} value={place()} options={options} disabled={create.busy()} onChange={(next) => picked.set(next)} />
      </DialogField>
    </Dialog>
  );
}
