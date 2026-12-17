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
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { contextTriggerFrame } from "../../ui/Menu";
import { Popover, popoverMargin, popoverRoom } from "../../ui/Popover";
import { CapsuleControls } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { PlaceContent } from "../composer/PlaceLabel";

const EXPANDED_ROWS = 12;
const RECENT_COUNT = 5;

export type ProjectChoice = { envId: string; projectId: string | null };

type Row =
  | { kind: "project"; project: ProjectView; nested: boolean; machine: boolean; disabled: boolean }
  | { kind: "machine"; env: EnvironmentView; open: boolean; count: number; adds: boolean }
  | { kind: "add"; envId: string }
  | { kind: "offline"; count: number; open: boolean }
  | { kind: "place"; env: EnvironmentView }
  | { kind: "pair" };

const online = (env: EnvironmentView) => env.connection === "online";
const machineName = (env: EnvironmentView) => environmentName(env, env.envId);
const placeName = (envId: string) => environmentName(environmentOf(envId), envId);

const machineCount = (row: Extract<Row, { kind: "machine" }>) => (row.adds || row.open ? undefined : String(row.count));

const threadTime = (thread: ThreadView) => thread.latestUserMessageAt ?? thread.createdAt;
const lastUsed = (project: ProjectView) => allThreadsOf(project).reduce((latest, thread) => Math.max(latest, threadTime(thread)), 0);

const machineOrder = (list: EnvironmentView[]) =>
  [...list].sort((a, b) => Number(online(b)) - Number(online(a)) || Number(b.envId === LOCAL) - Number(a.envId === LOCAL));

function rowId(row: Row): string {
  const ids: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => string } = {
    project: (value) => `project:${projectKey(value.project)}`,
    machine: (value) => `machine:${value.env.envId}`,
    add: (value) => `add:${value.envId}`,
    offline: () => "offline",
    place: (value) => `place:${value.env.envId}`,
    pair: () => "pair",
  };
  return (ids[row.kind] as (value: Row) => string)(row);
}

function rowLabel(row: Row): string {
  const labels: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => string } = {
    project: (value) => value.project.name,
    machine: (value) => value.adds ? t("new.addProjectOn", { env: machineName(value.env) }) : machineName(value.env),
    add: () => t("new.addProject"),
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
  onAdd: (envId: string) => void;
}) {
  const open = signal(false);
  const query = signal("");
  const mode = signal<"projects" | "places">("projects");
  const expanded = signal<string | null>(null);
  const offlineOpen = signal(false);
  const room = popoverRoom(open);
  const fit = () => room.fit("top");
  const capsule = CapsuleControls();
  let afterClose: (() => void) | undefined;
  const close = () => {
    open.set(false);
    query.set("");
    mode.set("projects");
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
  const scratchEnv = () => (reachable(props.envId) ? props.envId : machines().find(online)?.envId ?? LOCAL);
  const projectRow = (project: ProjectView, nested: boolean, machine: boolean): Row =>
    ({ kind: "project", project, nested, machine, disabled: !reachable(project.envId) });
  const fits = () => machines().length + projects().length <= EXPANDED_ROWS;
  const rows = computed((): { group?: string; row: Row }[] => {
    const text = query().trim().toLowerCase();
    if (mode() === "places") {
      return machines()
        .filter((env) => !text || machineName(env).toLowerCase().includes(text))
        .map((env) => ({ row: { kind: "place", env } }));
    }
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
          { row: { kind: "machine", env, open: true, count: workspacesIn(env.envId).length, adds: online(env) } as Row },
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
        const head: Row = { kind: "machine", env, open: opened, count: workspacesIn(env.envId).length, adds: false };
        return [
          { group: t("new.machines"), row: head },
          ...(opened ? [
            ...workspacesIn(env.envId).map((project) => ({ group: t("new.machines"), row: projectRow(project, true, false) })),
            { group: t("new.machines"), row: { kind: "add", envId: env.envId } as Row },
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
      add: () => false,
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
  const choose = (row: Row) => {
    const actions: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => void } = {
      project: (value) => {
        props.onChoose({ envId: value.project.envId, projectId: value.project.projectId });
        close();
      },
      machine: (value) => {
        if (value.adds) closeThen(() => props.onAdd(value.env.envId));
        else expanded.set(expanded() === value.env.envId ? null : value.env.envId);
      },
      add: (value) => closeThen(() => props.onAdd(value.envId)),
      offline: () => offlineOpen.set(!offlineOpen()),
      place: (value) => {
        if (mode() !== "places") return;
        props.onChoose({ envId: value.env.envId, projectId: null });
        close();
      },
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
        <PickerRow testID={value.adds ? `new-add-project-${value.env.envId}` : `new-machine-${value.env.envId}`} leading={<EnvIndicator envId={value.env.envId} size={16} />}
          label={machineName(value.env)} tone={online(value.env) ? "1" : "3"}
          detail={online(value.env) ? machineCount(value) : connectionDetail(value.env)}
          trailing={value.adds
            ? <Icon name="plus" size={14} tone="3" />
            : <If when={online(value.env)}><Icon name={value.open ? "chevron-down" : "chevron-right"} size={12} tone="3" /></If>} />
      ),
      add: (value) => <PickerRow testID={`new-add-project-${value.envId}`} icon="workspace-add" nested label={t("new.addProject")} tone="3" />,
      offline: (value) => (
        <PickerRow testID="new-machines-offline" icon="cloud" label={t("new.machinesOffline", { count: value.count })} tone="3"
          trailing={<Icon name={value.open ? "chevron-down" : "chevron-right"} size={12} tone="3" />} />
      ),
      place: (value) => (
        <PickerRow testID={`new-place-${value.env.envId}`} leading={<EnvIndicator envId={value.env.envId} size={16} />} nested={mode() !== "places"}
          label={machineName(value.env)} tone={reachable(value.env.envId) ? "1" : "3"}
          detail={reachable(value.env.envId) ? undefined : connectionDetail(value.env)}
          checked={mode() === "places" && props.scratch && props.envId === value.env.envId} />
      ),
      pair: () => <PickerRow testID="new-add-environment" icon="plus" label={t("remote.add")} tone="3" />,
    };
    return (views[row.kind] as (value: Row) => JSX.Element)(row);
  };
  const footer = () => (
    <>
      <View testID="new-no-workspace" role="button" focusable accessibilityLabel={t("new.noWorkspace")}
        class="-ml-2 h-8 min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 rounded-(--radius-row) px-2 hover:bg-surface-2"
        onPress={() => {
          if (!reachable(scratchEnv())) return;
          props.onChoose({ envId: scratchEnv(), projectId: null });
          close();
        }}>
        <Icon name="chat" size={16} tone="3" />
        <Txt grow lines={1}>{t("new.noWorkspace")}</Txt>
        <If when={props.scratch}><Icon name="check" size={14} tone="2" /></If>
      </View>
      <View testID="new-no-workspace-place" role="button" focusable accessibilityLabel={t("new.chooseScratchPlace")}
        class="-mr-2 h-7 shrink-0 cursor-pointer flex-row items-center gap-1.5 rounded-(--radius-row) px-2 hover:bg-surface-2"
        onPress={() => {
          mode.set("places");
          query.set("");
        }}>
        <EnvIndicator envId={scratchEnv()} />
        <Txt size="small" tone="3" lines={1}>{placeName(scratchEnv())}</Txt>
        <Icon name="chevron-down" size={12} tone="3" />
      </View>
    </>
  );
  return (
    <Popover open={open()} placement={fit().placement} align="start" margin={popoverMargin()} onOpenChange={(value) => (value ? open.set(true) : close())}
      onClose={() => {
        const run = afterClose;
        afterClose = undefined;
        if (run) later(0, run);
      }} trigger={
      <View ref={room.ref} testID="new-project-menu" accessibilityLabel={t("new.project")}
        class={`${contextTriggerFrame(capsule)} cursor-pointer hover:bg-surface-2 aria-expanded:bg-surface-3`}>
        <PlaceContent envId={props.envId} scratch={props.scratch} name={props.scratch ? t("new.noWorkspace") : (props.project?.name ?? t("new.project"))} />
        <If when={reachable(props.envId) || !isLive() ? undefined : environmentOf(props.envId)}>
          {(env) => <Txt size="small" tone="warning" lines={1} shrink>{connectionDetail(env())}</Txt>}
        </If>
      </View>
    }>
      <If when={open()}>
        <View class="w-[320px] max-w-full">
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
            placeholder={mode() === "places" ? t("new.scratchPlace") : t("new.searchProjects")}
            accessibilityLabel={t("new.project")}
            searchPrefix={mode() === "places"
              ? <IconButton icon="arrow-left" size={20} iconSize={14} label={t("picker.back")} testID="new-places-back" onPress={() => mode.set("projects")} />
              : undefined}
            empty={<Txt tone="3">{mode() === "places" ? t("new.noMatchingMachines") : t("new.noMatchingProjects")}</Txt>}
            footer={mode() === "projects" ? footer() : undefined}
            onOpenChange={(value) => {
              if (value) return;
              if (mode() === "places") mode.set("projects");
              else close();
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
  );
}
