import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { later } from "../../lib/timers";
import { connectionDetail } from "../../shared/connection";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { MachineMark } from "../../shared/MachineMark";
import { matchesMachine } from "../../shared/machineSearch";
import { environmentName, groupName, machineName, shortPath } from "../../shared/names";
import { preferredGroupProject } from "../../store/selection";
import { allThreadsOf, environmentOf, environments, hasPermission, LOCAL, projectGroups, projectKey, unanswered } from "../../store/session";
import type { EnvironmentView, ProjectGroupView, ProjectView } from "../../store/types";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { ControlRow } from "../../ui/ControlRow";
import { MicroButton } from "../../ui/IconButton";
import { contextTriggerFrame } from "../../ui/Menu";
import { Popover, popoverMargin, popoverRoom } from "../../ui/Popover";
import { CapsuleControls, contextClear, contextGroupFill } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { machinePose, placeNote, placeSlot } from "../composer/PlaceLabel";
import { draftPlace, DraftPlaceNote } from "./DraftPlace";
import { PickerRow } from "./PickerRow";
import { addCheckout, blockedReason, DraftMachines, draftMachinesHeight, offersMachines, readOnlyReason } from "./ProjectMachines";

export type ProjectChoice = { envId: string; projectId: string | null };

type ProjectRow = { group: ProjectGroupView; project: ProjectView; where?: string };

const lastUsed = (group: ProjectGroupView) => group.members.flatMap(allThreadsOf)
  .reduce((latest, thread) => Math.max(latest, thread.latestUserMessageAt ?? thread.createdAt), 0);

const matchesHost = (query: string, env: EnvironmentView) => matchesMachine(query, machineName(env), env.advertisedLabel, environmentName(env));

function placeOf({ targets }: ProjectGroupView): string | undefined {
  const only = targets[0];
  if (targets.length > 1) return tn("map.machines", targets.length);
  return only && only.envId !== LOCAL ? machineName(environmentOf(only.envId)) : undefined;
}

export function ProjectPicker(props: {
  envId: string;
  project: ProjectView | undefined;
  scratch: boolean;
  onChoose: (choice: ProjectChoice) => void;
  onClear: () => void;
  onAdd: (envId: string) => void;
  onDone: () => void;
}) {
  const open = signal(false);
  const query = signal("");
  const room = popoverRoom(open);
  const fit = () => room.fit("top");
  const capsule = CapsuleControls();
  const place = draftPlace(() => props.envId);
  const several = () => environments().length > 1;
  let afterClose: (() => void) | undefined;
  const close = () => {
    open.set(false);
    query.set("");
  };
  const ordered = computed(() => projectGroups().map((group) => ({ group, used: lastUsed(group) }))
    .sort((a, b) => b.used - a.used).map(({ group }) => group));
  const text = () => query().trim().toLowerCase();
  const hosts = computed(() => (text() && several() ? environments().filter((env) => matchesHost(text(), env)) : []));
  const projects = computed((): ProjectRow[] => {
    const ids = new Set(hosts().map((env) => env.envId));
    const rows = ordered().flatMap((group): ProjectRow[] => {
      const there = group.targets.find((target) => ids.has(target.envId));
      if (there) return [{ group, project: there, where: machineName(environmentOf(there.envId)) }];
      const named = [group.name, ...group.members.map((member) => member.name)].some((name) => name.toLowerCase().includes(text()));
      return named ? [{ group, project: preferredGroupProject(group), where: placeOf(group) }] : [];
    });
    return rows.sort((a, b) => Number(hasPermission(b.project.envId, "operate")) - Number(hasPermission(a.project.envId, "operate")));
  });
  const rows = computed(() => new Map<string, ProjectRow | EnvironmentView>([
    ...projects().map((row) => [`project:${row.group.key}`, row] as const),
    ...hosts().map((env) => [`machine:${env.envId}`, env] as const),
  ]));
  const targetOf = (row: ProjectRow | EnvironmentView): ProjectChoice => "group" in row
    ? { envId: row.project.envId, projectId: row.project.projectId }
    : { envId: row.envId, projectId: null };
  const items = (): CommandItem[] => [...rows()].map(([id, row]) => ({
    id, label: "group" in row ? row.group.name : machineName(row), disabled: blockedReason(targetOf(row).envId) !== undefined,
  }));
  const chosen = (group: ProjectGroupView) => {
    const { project } = props;
    return !props.scratch && project !== undefined && group.members.some((member) => projectKey(member) === projectKey(project));
  };
  const render = (row: () => ProjectRow | EnvironmentView) => {
    const project = () => {
      const current = row();
      return "group" in current ? current : undefined;
    };
    const host = () => targetOf(row()).envId;
    const reason = () => blockedReason(host());
    return (
      <If when={project()} else={
        <PickerRow testID={`new-machine-${host()}`} leading={<EnvIndicator envId={host()} size={16} tip />} label={machineName(environmentOf(host()))}
          detail={readOnlyReason(host()) ?? t("new.noWorkspace")} tone={reason() ? "3" : "1"} checked={props.scratch && props.envId === host()} />
      }>
        {(entry) => <PickerRow testID={`new-project-${projectKey(entry().project)}`} icon="folder" label={entry().group.name} detail={reason() ?? entry().where}
          tone={reason() ? "3" : "1"} checked={chosen(entry().group)} />}
      </If>
    );
  };
  const clearable = () => !props.scratch && props.project !== undefined;
  const project = () => (props.scratch ? undefined : props.project);
  const tip = () => {
    if (open() || !(several() || place.lost() || place.progress())) return undefined;
    const env = environmentOf(props.envId);
    return <Tip label={machineName(env)} detail={place.lost() ? connectionDetail(env) : place.progress()?.text ?? (project() && shortPath(project()?.workspaceRoot ?? ""))} placement="top" />;
  };
  const machines = () => !text() && offersMachines(props.envId, project());
  const closeThen = (run: () => void) => {
    afterClose = run;
    close();
  };
  return (
    <View class={`group relative ${placeSlot(placeNote(place.progress()) !== undefined)}`}>
      <Popover open={open()} placement={fit().placement} align="start" size="large" picker margin={popoverMargin()} onOpenChange={(value) => (value ? open.set(true) : close())}
        onClose={() => {
          const run = afterClose;
          afterClose = undefined;
          if (run) later(0, run);
        }} trigger={
        <View ref={room.ref} testID="new-project-menu" accessibilityLabel={t("new.project")} tooltip={tip()}
          class={`${contextTriggerFrame(capsule)} ${contextGroupFill}`}>
          <View class="shrink-0" classList={{ "group-hover:opacity-0 group-focus-within:opacity-0": clearable() }}>
            <MachineMark envId={props.envId} pose={machinePose(place.progress())} percent={place.progress()?.percent} />
          </View>
          <Txt size="small" tone="3" lines={1} shrink middle>
            {clearable() ? groupName(props.project) : t("new.chooseWorkspace")}
          </Txt>
          <DraftPlaceNote place={place} />
        </View>
      }>
        <If when={open()}>
          <View>
            <CommandPalette
              open
              anchored
              maxHeight={machines() ? (fit().height ?? Infinity) - draftMachinesHeight(project()) : fit().height}
              testID="new-project-picker"
              listTestID="new-project-list"
              items={items()}
              query={query()}
              filterable={false}
              separated
              skeleton
              loading={!text() && unanswered()}
              placeholder={several() ? t("new.searchProjects") : t("new.searchProjectsHere")}
              accessibilityLabel={t("new.project")}
              empty={<Txt tone="3">{text() ? t("new.noMatchingProjects") : t("sidebar.noWorkspaces")}</Txt>}
              action={{ icon: "workspace-add", label: t("new.addProjectMenu"), testID: "new-add-project", onPress: () => closeThen(() => props.onAdd(props.envId)) }}
              onOpenChange={(value) => {
                if (!value) close();
              }}
              onQueryChange={(value) => query.set(value)}
              renderItem={(entry) => <If when={rows().get(entry.id)}>{(row) => render(row)}</If>}
              onSelect={(id) => {
                const row = rows().get(id);
                if (row) props.onChoose(targetOf(row));
                closeThen(props.onDone);
              }}
            />
            <If when={machines()}>
              <DraftMachines envId={props.envId} project={project()}
                onChoose={(target) => { props.onChoose(target); closeThen(props.onDone); }}
                onAdd={(added) => closeThen(() => addCheckout(added, props.onChoose))} />
            </If>
          </View>
        </If>
      </Popover>
      <If when={clearable()}>
        <View class={contextClear}>
          <ControlRow height={24}><MicroButton icon="close" round tip={false} label={t("new.clearWorkspace")} testID="new-project-clear" onPress={props.onClear} /></ControlRow>
        </View>
      </If>
    </View>
  );
}
