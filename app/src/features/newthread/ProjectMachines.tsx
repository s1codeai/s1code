import { t } from "nsh/i18n";
import { connectionState } from "../../shared/connection";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { machineName, shortPath } from "../../shared/names";
import { canWriteSourceControlIn, environmentOf, environments, hasPermission, isOnline, projectGroup } from "../../store/session";
import type { ProjectView } from "../../store/types";
import { PaletteRow, PaletteSection, paletteSectionHeight } from "../../ui/CommandPalette";
import { addProjectTarget } from "./actions";
import { PickerRow } from "./PickerRow";
import type { ProjectChoice } from "./ProjectPicker";
import { checkoutKey, githubCheckout } from "./projectQuery";

const canRun = (envId: string) => hasPermission(envId, "operate");

export const readOnlyReason = (envId: string) => isOnline(envId) && !canRun(envId) ? t("sharing.access.readOnly") : undefined;

export const blockedReason = (envId: string) =>
  canRun(envId) ? undefined : readOnlyReason(envId) ?? connectionState(environmentOf(envId));

export function checkoutTargets(project: ProjectView) {
  const group = projectGroup(project);
  return [project, ...(group?.targets ?? []).filter((other) => other.envId !== project.envId)];
}

function machinesWithout(project: ProjectView) {
  if (!checkoutKey(project.repositoryIdentity)) return [];
  const known = new Set(checkoutTargets(project).map((target) => target.envId));
  return environments().map(({ envId }) => envId).filter((envId) => !known.has(envId) && canRun(envId));
}

const machinesFor = (project: ProjectView | undefined) => {
  if (!project) return environments().map((env) => ({ env, projectId: null as string | null, root: "" }));
  const checkouts = new Map(checkoutTargets(project).map((target) => [target.envId, target]));
  return environments().flatMap((env) => {
    const found = checkouts.get(env.envId);
    return found ? [{ env, projectId: found.projectId as string | null, root: found.workspaceRoot }] : [];
  });
};

const canAddTo = (project: ProjectView | undefined) => project !== undefined && machinesWithout(project).length > 0;

export const offersMachines = (envId: string, project: ProjectView | undefined) =>
  canAddTo(project) || machinesFor(project).some(({ env }) => env.envId !== envId && canRun(env.envId));

export const draftMachinesHeight = (project: ProjectView | undefined) =>
  paletteSectionHeight(machinesFor(project).length, canAddTo(project) ? 1 : 0);

export function addCheckout(project: ProjectView, onChoose: (target: ProjectChoice) => void) {
  const key = checkoutKey(project.repositoryIdentity);
  const destinations = machinesWithout(project);
  const envId = destinations[0];
  if (!key || !envId) return;
  const repository = githubCheckout(key);
  addProjectTarget.set({
    envId, destinations, repository, checkout: { key, name: project.name },
    source: repository && canWriteSourceControlIn(envId) ? "clone" : "folder",
    onReady: (projectId, chosen) => onChoose({ envId: chosen, projectId }),
  });
}

export function DraftMachines(props: { envId: string; project?: ProjectView; onChoose: (target: ProjectChoice) => void; onAdd: (project: ProjectView) => void }) {
  return (
    <PaletteSection title={t("new.runOn")} testID="new-run-on" rows={machinesFor(props.project).length} fixed={
      <If when={canAddTo(props.project) ? props.project : undefined}>
        {(project) => (
          <PaletteRow testID="new-run-on-add" label={t("new.addCheckout")} onPress={() => props.onAdd(project())}>
            <PickerRow icon="plus" label={t("new.addCheckout")} tone="2" />
          </PaletteRow>
        )}
      </If>
    }>
      <Each of={machinesFor(props.project)} key={({ env }) => env.envId}>
        {(item) => {
          const envId = () => item().env.envId;
          const chosen = () => envId() === props.envId;
          return (
            <PaletteRow testID={`new-run-on-${envId()}`} label={machineName(item().env)} checked={chosen()} disabled={!canRun(envId())}
              tip={item().root ? shortPath(item().root) : undefined} onPress={() => props.onChoose({ envId: envId(), projectId: item().projectId })}>
              <PickerRow leading={<EnvIndicator envId={envId()} size={16} tip />} label={machineName(item().env)} detail={readOnlyReason(envId())} checked={chosen()} />
            </PaletteRow>
          );
        }}
      </Each>
    </PaletteSection>
  );
}
