import { computed, signal, View, type JSX } from "nsh";
import { later } from "../../lib/timers";
import { t } from "nsh/i18n";
import { allThreadsOf, environmentOf, environments, isLive, LOCAL, projectKey, workspacesIn } from "../../store/session";
import type { EnvironmentView, ProjectView, ThreadView } from "../../store/types";
import { connectionDetail } from "../../shared/connection";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName } from "../../shared/names";
import { openPairDialog } from "../environments/actions";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { placeSlot, StatusMark, StatusText } from "../composer/PlaceLabel";
import { placeStatus } from "../composer/placeStatus";
import { contextTriggerFrame } from "../../ui/Menu";
import { Popover, popoverMargin, popoverRoom } from "../../ui/Popover";
import { CapsuleControls, focusRing, pressScale } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

const EXPANDED_ROWS = 12;
const RECENT_COUNT = 5;

export type ProjectChoice = { envId: string; projectId: string | null };

type Row =
  | { kind: "project"; project: ProjectView; nested: boolean; machine: boolean; disabled: boolean }
  | { kind: "machine"; env: EnvironmentView; open: boolean; count: number; place: boolean }
  | { kind: "scratch"; envId: string }
  | { kind: "offline"; count: number; open: boolean }
  | { kind: "place"; env: EnvironmentView }
  | { kind: "pair" };

const online = (env: EnvironmentView) => env.connection === "online";
const machineName = (env: EnvironmentView) => environmentName(env, env.envId);
const placeName = (envId: string) => environmentName(environmentOf(envId), envId);

const machineCount = (row: Extract<Row, { kind: "machine" }>) => (row.place || row.open ? undefined : String(row.count));

const threadTime = (thread: ThreadView) => thread.latestUserMessageAt ?? thread.createdAt;
const lastUsed = (project: ProjectView) => allThreadsOf(project).reduce((latest, thread) => Math.max(latest, threadTime(thread)), 0);

const machineOrder = (list: EnvironmentView[]) =>
  [...list].sort((a, b) => Number(online(b)) - Number(online(a)) || Number(b.envId === LOCAL) - Number(a.envId === LOCAL));

function rowId(row: Row): string {
  const ids: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => string } = {
    project: (value) => `project:${projectKey(value.project)}`,
    machine: (value) => `machine:${value.env.envId}`,
    scratch: (value) => `scratch:${value.envId}`,
    offline: () => "offline",
    place: (value) => `place:${value.env.envId}`,
    pair: () => "pair",
  };
  return (ids[row.kind] as (value: Row) => string)(row);
}

function rowLabel(row: Row): string {
  const labels: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => string } = {
    project: (value) => value.project.name,
    machine: (value) => machineName(value.env),
    scratch: () => t("new.noWorkspace"),
    offline: (value) => t("new.machinesOffline", { count: value.count }),
    place: (value) => machineName(value.env),
    pair: () => t("remote.add"),
  };
  return (labels[row.kind] as (value: Row) => string)(row);
}

export function PickerRow(props: { icon?: IconName; leading?: JSX.Element; label: string; detail?: string; nested?: boolean; tone?: "1" | "3"; checked?: boolean; trailing?: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class="h-8 w-full min-w-0 flex-row items-center gap-2" classList={{ "pl-6": props.nested === true }}>
      <If when={props.leading} else={<If when={props.icon}>{(name) => <Icon name={name()} size={16} tone="3" />}</If>}>
        {(leading) => leading()}
      </If>
      <Txt grow lines={1} middle tone={props.tone ?? "1"}>{props.label}</Txt>
      <If when={props.detail}>{(detail) => <View class="min-w-0 max-w-[55%] shrink-0"><Txt size="small" tone="3" lines={1} middle>{detail()}</Txt></View>}</If>
      <If when={props.checked}><Icon name="check" size={14} tone="2" /></If>
      {props.trailing}
    </View>
  );
}

export function ProjectPicker(props: {
  envId: string;
  project: ProjectView | undefined;
  scratch: boolean;
  onChoose: (choice: ProjectChoice) => void;
  onClear: () => void;
  onAdd: (envId: string) => void;
}) {
  const open = signal(false);
  const query = signal("");
  const expanded = signal<string | null>(null);
  const offlineOpen = signal(false);
  const room = popoverRoom(open);
  const fit = () => room.fit("top");
  const capsule = CapsuleControls();
  let afterClose: (() => void) | undefined;
  const close = () => {
    open.set(false);
    query.set("");
  };
  const closeThen = (run: () => void) => {
    afterClose = run;
    close();
  };
  const machines = computed(() => machineOrder(environments()));
  const projects = computed(() => machines().flatMap((env) => workspacesIn(env.envId)));
  const recency = computed(() => new Map(projects().map((project) => [projectKey(project), lastUsed(project)])));
  const byRecency = (list: ProjectView[]) => [...list].sort((a, b) => (recency().get(projectKey(b)) ?? 0) - (recency().get(projectKey(a)) ?? 0));
  const reachable = (envId: string) => isLive() && online(environmentOf(envId) ?? ({ connection: "offline" } as EnvironmentView));
  const projectRow = (project: ProjectView, nested: boolean, machine: boolean): Row =>
    ({ kind: "project", project, nested, machine, disabled: !reachable(project.envId) });
  const fits = () => machines().length + projects().length <= EXPANDED_ROWS;
  const rows = computed((): { group?: string; row: Row }[] => {
    const text = query().trim().toLowerCase();
    if (text) {
      const matches = projects().filter((project) => `${project.name} ${placeName(project.envId)}`.toLowerCase().includes(text));
      return byRecency(matches)
        .sort((a, b) => Number(reachable(b.envId)) - Number(reachable(a.envId)))
        .map((project) => ({ row: projectRow(project, false, machines().length > 1) }));
    }
    const pair = { row: { kind: "pair" } as Row };
    if (fits()) {
      return [
        ...machines().flatMap((env) => [
          { row: { kind: "machine", env, open: true, count: workspacesIn(env.envId).length, place: true } as Row },
          ...workspacesIn(env.envId).map((project) => ({ row: projectRow(project, true, false) })),
        ]),
        pair,
      ];
    }
    const live = machines().filter(online);
    const offline = machines().filter((env) => !online(env));
    const recent = byRecency(projects().filter((project) => reachable(project.envId))).slice(0, RECENT_COUNT);
    return [
      ...recent.map((project) => ({ group: t("new.recent"), row: projectRow(project, false, true) })),
      ...live.flatMap((env) => {
        const opened = expanded() === env.envId;
        const head: Row = { kind: "machine", env, open: opened, count: workspacesIn(env.envId).length, place: false };
        return [
          { group: t("new.machines"), row: head },
          ...(opened ? [
            ...workspacesIn(env.envId).map((project) => ({ group: t("new.machines"), row: projectRow(project, true, false) })),
            { group: t("new.machines"), row: { kind: "scratch", envId: env.envId } as Row },
          ] : []),
        ];
      }),
      ...(offline.length > 0 ? [
        { group: t("new.machines"), row: { kind: "offline", count: offline.length, open: offlineOpen() } as Row },
        ...(offlineOpen() ? offline.map((env) => ({ group: t("new.machines"), row: { kind: "place", env } as Row })) : []),
      ] : []),
      { group: t("new.machines"), ...pair },
    ];
  });
  const byId = computed(() => new Map(rows().map((entry) => [rowId(entry.row), entry.row])));
  const disabled = (row: Row) => {
    const checks: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => boolean } = {
      project: (value) => value.disabled,
      machine: (value) => !online(value.env),
      scratch: (value) => !reachable(value.envId),
      offline: () => false,
      place: (value) => !reachable(value.env.envId),
      pair: () => false,
    };
    return (checks[row.kind] as (value: Row) => boolean)(row);
  };
  const items = (): CommandItem[] => rows().map((entry) => ({
    id: rowId(entry.row),
    label: rowLabel(entry.row),
    group: entry.group,
    disabled: disabled(entry.row),
  }));
  const selected = (project: ProjectView) => !props.scratch && props.project !== undefined && projectKey(project) === projectKey(props.project);
  const scratchHere = (envId: string) => props.scratch && props.envId === envId;
  const chooseScratch = (envId: string) => {
    props.onChoose({ envId, projectId: null });
    close();
  };
  const choose = (row: Row) => {
    const actions: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => void } = {
      project: (value) => {
        props.onChoose({ envId: value.project.envId, projectId: value.project.projectId });
        close();
      },
      machine: (value) => {
        if (value.place) chooseScratch(value.env.envId);
        else expanded.set(expanded() === value.env.envId ? null : value.env.envId);
      },
      scratch: (value) => chooseScratch(value.envId),
      offline: () => offlineOpen.set(!offlineOpen()),
      place: () => undefined,
      pair: () => closeThen(openPairDialog),
    };
    (actions[row.kind] as (value: Row) => void)(row);
  };
  const render = (row: Row) => {
    const views: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => JSX.Element } = {
      project: (value) => (
        <PickerRow testID={`new-project-${projectKey(value.project)}`} icon="folder" nested={value.nested} label={value.project.name}
          detail={value.machine ? placeName(value.project.envId) : undefined} tone={value.disabled ? "3" : "1"} checked={selected(value.project)} />
      ),
      machine: (value) => (
        <PickerRow testID={`new-machine-${value.env.envId}`} leading={<EnvIndicator envId={value.env.envId} size={16} />}
          label={machineName(value.env)} tone={online(value.env) ? "1" : "3"}
          detail={online(value.env) ? machineCount(value) : connectionDetail(value.env)}
          checked={value.place && scratchHere(value.env.envId)}
          trailing={value.place ? undefined : <If when={online(value.env)}><Icon name={value.open ? "chevron-down" : "chevron-right"} size={12} tone="3" /></If>} />
      ),
      scratch: (value) => (
        <PickerRow testID={`new-scratch-${value.envId}`} icon="chat" nested label={t("new.noWorkspace")} tone="3" checked={scratchHere(value.envId)} />
      ),
      offline: (value) => (
        <PickerRow testID="new-machines-offline" icon="cloud" label={t("new.machinesOffline", { count: value.count })} tone="3"
          trailing={<Icon name={value.open ? "chevron-down" : "chevron-right"} size={12} tone="3" />} />
      ),
      place: (value) => (
        <PickerRow testID={`new-place-${value.env.envId}`} leading={<EnvIndicator envId={value.env.envId} size={16} />} nested
          label={machineName(value.env)} tone="3" detail={connectionDetail(value.env)} />
      ),
      pair: () => <PickerRow testID="new-add-environment" icon="plus" label={t("remote.add")} tone="3" />,
    };
    return (views[row.kind] as (value: Row) => JSX.Element)(row);
  };
  const clearable = () => !props.scratch && props.project !== undefined;
  const status = placeStatus(() => props.envId, () => props.envId);
  const update = () => {
    const current = status();
    return current?.state === "updating" || current?.state === "done" ? current : undefined;
  };
  return (
    <View class={`group relative ${placeSlot(update() !== undefined)}`}>
      <Popover open={open()} placement={fit().placement} align="start" size="large" margin={popoverMargin()} onOpenChange={(value) => (value ? open.set(true) : close())}
        onClose={() => {
          const run = afterClose;
          afterClose = undefined;
          if (run) later(0, run);
        }} trigger={
        <View ref={room.ref} testID="new-project-menu" accessibilityLabel={t("new.project")}
          class={`${contextTriggerFrame(capsule)} group-hover:bg-surface-2 aria-expanded:bg-surface-3`}>
          <View class="shrink-0" classList={{ "group-hover:opacity-0 group-focus-within:opacity-0": clearable() }}>
            <If when={update()} else={<EnvIndicator envId={props.envId} />}>
              {(current) => <StatusMark envId={props.envId} status={current()} />}
            </If>
          </View>
          <Txt size="small" tone="3" lines={1} shrink middle>
            {clearable() ? props.project?.name ?? "" : t("new.chooseWorkspace")}
          </Txt>
          <If when={update()} else={
            <If when={reachable(props.envId) || !isLive() ? undefined : environmentOf(props.envId)}>
              {(env) => <Txt size="small" tone="warning" lines={1} shrink>{connectionDetail(env())}</Txt>}
            </If>
          }>
            {(current) => <StatusText status={current()} />}
          </If>
        </View>
      }>
        <If when={open()}>
          <View>
            <CommandPalette
              open
              anchored
              maxHeight={fit().height}
              testID="new-project-picker"
              listTestID="new-project-list"
              items={items()}
              query={query()}
              filterable={false}
              separated
              placeholder={t("new.searchProjects")}
              accessibilityLabel={t("new.project")}
              empty={<Txt tone="3">{t("new.noMatchingProjects")}</Txt>}
              action={{ icon: "workspace-add", label: t("new.addProjectMenu"), testID: "new-add-project", onPress: () => closeThen(() => props.onAdd(props.envId)) }}
              onOpenChange={(value) => {
                if (!value) close();
              }}
              onQueryChange={(value) => query.set(value)}
              renderItem={(entry) => {
                const row = byId().get(entry.id);
                return row ? render(row) : <View />;
              }}
              onSelect={(id) => {
                const row = byId().get(id);
                if (row) choose(row);
              }}
            />
          </View>
        </If>
      </Popover>
      <If when={clearable()}>
        <View class="absolute inset-y-0 left-[3px] justify-center opacity-0 group-hover:opacity-100 group-focus-within:opacity-100">
          <View testID="new-project-clear" role="button" accessibilityLabel={t("new.clearWorkspace")} onPress={props.onClear}
            class={`size-5 items-center justify-center rounded-(--radius-glyph) hover:bg-surface-3 ${pressScale} ${focusRing}`}>
            <Icon name="close" size={14} tone="3" hoverTone="1" />
          </View>
        </View>
      </If>
    </View>
  );
}
