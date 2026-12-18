import { computed, resource, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { later, pending } from "../../lib/timers";
import { openSettings } from "../../shared/dialogs";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { failureText } from "../../shared/failures";
import { environmentName } from "../../shared/names";
import { environmentOf, environments, isOnline, projectKey, workspaces, workspacesIn } from "../../store/session";
import { githubAppAccess } from "../../store/settings";
import { addProjectAt, browseFolders, cloneProject, createNamedProject, lookupSourceRepository, searchSourceRepositories } from "../../store/threads";
import type { ActionResult, EnvironmentView, ProjectView } from "../../store/types";
import { Button } from "../../ui/Button";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { contextTriggerFrame } from "../../ui/Menu";
import { Popover, popoverMargin } from "../../ui/Popover";
import { CapsuleControls } from "../../ui/styles";
import { TextField } from "../../ui/TextField";
import { errorStatus, StatusLine } from "../../ui/Status";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { openPairDialog } from "../environments/actions";
import { newChat } from "../sidebar/actions";
import { addProjectTarget, choosesFolderNatively, folderFailure, pickProject } from "./actions";
import { PickerRow } from "./ProjectPicker";
import { classifyProjectQuery, cloneLocation, folderOf, leafOf, projectBase, remotePath, type ProjectQuery } from "./projectQuery";

const SEARCH_DELAY = 200;
const NAME_REPOSITORIES = 5;

type Clone = { kind: "clone"; label: string; url: string; repository: string | null; lookup: boolean; private: boolean; project?: ProjectView };
type Row =
  | { kind: "folder"; path: string; name: string; repository: boolean; into: string; project?: ProjectView }
  | { kind: "here"; path: string; project?: ProjectView }
  | { kind: "create"; name: string; path: string | null; where: string }
  | Clone
  | { kind: "signin" };
type Entry = { group: string; row: Row };
type AccessCheck = { envId: string; owner: string; repository: string };

const machineName = (env: EnvironmentView) => environmentName(env, env.envId);
const placeName = (envId: string) => environmentName(environmentOf(envId), envId);
const online = (env: EnvironmentView) => env.connection === "online";
const trimSlash = (path: string) => path.replace(/[\\/]+$/, "") || "/";
const inside = (dir: string, name: string) => `${dir === "/" ? "" : dir}/${name}/`;

function rowId(row: Row): string {
  const ids: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => string } = {
    folder: (value) => `folder:${value.path}`,
    here: () => "here",
    create: () => "create",
    clone: (value) => `clone:${value.url}`,
    signin: () => "signin",
  };
  return (ids[row.kind] as (value: Row) => string)(row);
}

function rowLabel(row: Row, envId: string): string {
  const labels: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => string } = {
    folder: (value) => value.name,
    here: () => t("addProject.thisFolder"),
    create: (value) => t("addProject.create", { name: value.name }),
    clone: (value) => value.label,
    signin: () => t("addProject.signInNeeded", { env: placeName(envId) }),
  };
  return (labels[row.kind] as (value: Row) => string)(row);
}

const existing = (row: Row) => ("project" in row ? row.project : undefined);

function actionLabel(row: Row): string {
  if (existing(row)) return t("addProject.action.open");
  const labels: Record<Row["kind"], () => string> = {
    folder: () => t("addProject.action.add"),
    here: () => t("addProject.action.add"),
    create: () => t("addProject.action.create"),
    clone: () => t("addProject.action.clone"),
    signin: () => t("addProject.action.signIn"),
  };
  return labels[row.kind]();
}

const projectAt = (envId: string, path: string) => workspacesIn(envId).find((project) => project.workspaceRoot === path);

function projectForRepository(envId: string, repository: string | null) {
  if (!repository) return undefined;
  const key = `github.com/${repository}`.toLowerCase();
  return workspacesIn(envId).find((project) => [project.repositoryIdentity?.canonicalKey, project.repositoryIdentity?.originKey].includes(key));
}

function browseDirectory(query: ProjectQuery, envId: string): string {
  if (query.kind !== "browse" || !query.path) return projectBase(envId);
  return /[\\/]$/.test(query.path) ? trimSlash(query.path) : folderOf(query.path) || "/";
}

function folderPath(query: ProjectQuery, envId: string): string | null {
  if (query.kind === "browse") return query.path ?? projectBase(envId) + "/";
  if (query.kind === "name") return `${projectBase(envId)}/${query.name}`;
  return null;
}

function repositoryQuery(query: ProjectQuery): string | null {
  if (query.kind === "owner") return query.query;
  if (query.kind === "name") return query.name;
  return null;
}

function cloneFailure(result: ActionResult): string {
  if (result.detail === "invalid_clone_url") return t("clone.invalidUrl");
  if (result.detail === "clone_destination_not_empty") return t("clone.destinationNotEmpty");
  if (result.detail === "clone_destination_unavailable") return t("clone.destinationUnavailable");
  if (result.detail === "project_cloning") return t("clone.destinationBusy");
  return failureText(result.code);
}

function createFailure(reason: string | null | undefined, code: Parameters<typeof failureText>[0]): string {
  if (reason === "clone_destination_not_empty") return t("clone.destinationNotEmpty");
  if (reason === "project_destination_unavailable") return t("clone.destinationUnavailable");
  return failureText(code);
}

function repositoryFailure(reason?: string | null) {
  if (reason === "not-found") return t("repository.notFound");
  if (reason === "unauthenticated") return t("repository.signIn");
  return t("repository.lookupFailed");
}

async function suggestAppAccess(target: AccessCheck) {
  if (await githubAppAccess(target.envId, target.repository) !== "notCovered") return;
  showToast(() => t("settings.githubApp.accessTitle", { owner: target.owner }),
    { detail: () => t("settings.githubApp.accessDetail", { repository: target.repository }) });
}

const accessChecks = new Map<string, AccessCheck>();

function afterClone(projects: ProjectView[]) {
  for (const project of projects) {
    const target = accessChecks.get(projectKey(project));
    const phase = project.cloneStatus?.phase;
    if (!target || !phase || phase === "running") continue;
    accessChecks.delete(projectKey(project));
    if (phase === "done") void suggestAppAccess(target);
  }
}

export function AddProjectHost() {
  watch(workspaces, afterClone);
  return <If when={addProjectTarget()}>{(target) => <AddProject envId={target().envId} query={target().query} />}</If>;
}

function MachineMenu(props: { envId: string; onChoose: (envId: string) => void; onPair: () => void }) {
  const open = signal(false);
  const query = signal("");
  const capsule = CapsuleControls();
  let pairing = false;
  const machines = () => [...environments()].sort((a, b) => Number(online(b)) - Number(online(a)));
  const items = (): CommandItem[] => machines().map((env) => ({ id: env.envId, label: machineName(env), disabled: !online(env), checked: env.envId === props.envId }));
  return (
    <Popover open={open()} placement="bottom" align="end" margin={popoverMargin()} onOpenChange={(value) => { open.set(value); query.set(""); }}
      onClose={() => {
        if (!pairing) return;
        pairing = false;
        later(0, props.onPair);
      }} trigger={
      <View testID="add-project-machine" accessibilityLabel={t("addProject.machine")}
        class={`${contextTriggerFrame(capsule)} cursor-pointer hover:bg-surface-2 aria-expanded:bg-surface-3`}>
        <EnvIndicator envId={props.envId} />
        <Txt size="small" tone="2" lines={1} shrink>{placeName(props.envId)}</Txt>
        <Icon name="chevron-down" size={12} tone="3" />
      </View>
    }>
      <If when={open()}>
        <View class="w-[260px] max-w-full">
          <CommandPalette open anchored testID="add-project-machines" listTestID="add-project-machine-list" items={items()} query={query()}
            placeholder={t("addProject.searchMachines")} accessibilityLabel={t("addProject.machine")}
            empty={<Txt tone="3">{t("new.noMatchingMachines")}</Txt>}
            footer={
              <View testID="add-project-pair" role="button" focusable accessibilityLabel={t("remote.add")}
                class="-mx-2 h-8 min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 rounded-(--radius-row) px-2 hover:bg-surface-2"
                onPress={() => { pairing = true; open.set(false); }}>
                <Icon name="plus" size={16} tone="3" />
                <Txt grow lines={1} tone="2">{t("remote.add")}</Txt>
              </View>
            }
            onOpenChange={(value) => { if (!value) open.set(false); }}
            onQueryChange={(value) => query.set(value)}
            renderItem={(entry) => {
              const env = environmentOf(entry.id);
              return (
                <PickerRow testID={`add-project-machine-${entry.id}`} leading={<EnvIndicator envId={entry.id} size={16} />} label={entry.label}
                  tone={env && online(env) ? "1" : "3"} checked={entry.checked} />
              );
            }}
            onSelect={(id) => { open.set(false); props.onChoose(id); }} />
        </View>
      </If>
    </Popover>
  );
}

function AddProject(props: { envId: string; query: string }) {
  const env = signal(props.envId);
  const query = signal(props.query);
  const settled = signal(props.query);
  const armed = signal<string | null>(null);
  const highlighted = signal<string | null>(null);
  const destination = signal<string | null>(null);
  const editing = signal(false);
  const error = signal<string | null>(null);
  const debounce = pending();
  watch(query, (value) => {
    if (value !== settled()) debounce.after(SEARCH_DELAY, () => settled.set(value));
    return debounce.cancel;
  });
  watch(() => [settled(), env()] as const, () => {
    armed.set(null);
    destination.set(null);
    editing.set(false);
    error.set(null);
  });
  const parsed = computed(() => classifyProjectQuery(settled()));
  const live = () => isOnline(env());
  const folders = resource(() => {
    const path = folderPath(parsed(), env());
    return path && live() ? JSON.stringify([env(), path]) : null;
  }, (key) => {
    const [envId, path] = JSON.parse(key) as [string, string];
    return browseFolders(envId, path);
  });
  const repositories = resource(() => {
    const text = repositoryQuery(parsed());
    return text && live() ? JSON.stringify([env(), text]) : null;
  }, (key) => {
    const [envId, text] = JSON.parse(key) as [string, string];
    return searchSourceRepositories(envId, text);
  });
  const directory = () => browseDirectory(parsed(), env());
  const up = () => {
    const dir = directory();
    if (parsed().kind !== "browse" || dir === "~" || dir === "/") return null;
    return (folderOf(dir) || "/").replace(/[\\/]?$/, "/");
  };
  const typedLeaf = () => {
    const value = parsed();
    if (value.kind === "name") return value.name;
    return value.kind === "browse" && value.path && !/[\\/]$/.test(value.path) ? leafOf(value.path) : "";
  };
  const visible = () => (folders()?.entries ?? []).filter((entry) => !entry.name.startsWith(".") || typedLeaf().startsWith("."));
  const folderRows = (group: string): Entry[] => visible().map((entry) => ({
    group,
    row: { kind: "folder", path: entry.fullPath, name: entry.name, repository: entry.repository, into: inside(directory(), entry.name), project: projectAt(env(), entry.fullPath) },
  }));
  const repositoryRows = (group: string, limit: number): Entry[] => {
    const result = repositories();
    if (result?.reason === "unauthenticated") return [{ group, row: { kind: "signin" } }];
    return (result?.repositories ?? []).slice(0, limit).map((repository) => ({
      group,
      row: { kind: "clone", label: repository.nameWithOwner, url: repository.sshUrl, repository: repository.nameWithOwner, lookup: false,
        private: repository.private, project: projectForRepository(env(), repository.nameWithOwner) },
    }));
  };
  const browseRows = (path: string | null): Entry[] => {
    const dir = directory();
    const listing = folders();
    const rows: Entry[] = [];
    if (path && /[\\/]$/.test(path) && listing?.parentPath && !listing.error) {
      rows.push({ group: dir, row: { kind: "here", path: listing.parentPath, project: projectAt(env(), listing.parentPath) } });
    }
    rows.push(...folderRows(dir));
    const leaf = path ? leafOf(path) : "";
    if (path && listing && !folders.loading() && rows.length === 0 && leaf && leaf !== "~") {
      const target = trimSlash(path);
      rows.push({ group: t("addProject.newProject"), row: { kind: "create", name: leaf, path: target, where: folderOf(target) || "/" } });
    }
    return rows;
  };
  const kinds: { [K in ProjectQuery["kind"]]: (value: Extract<ProjectQuery, { kind: K }>) => Entry[] } = {
    browse: (value) => browseRows(value.path),
    name: (value) => {
      const base = projectBase(env());
      const rows = folderRows(base);
      rows.push({ group: rows.length ? base : t("addProject.newProject"), row: { kind: "create", name: value.name, path: null, where: base } });
      return [...rows, ...repositoryRows(t("addProject.github"), NAME_REPOSITORIES)];
    },
    owner: (value) => {
      const rows = repositoryRows(t("addProject.github"), Number.POSITIVE_INFINITY);
      const typed = value.repository;
      if (typed && !rows.some((entry) => entry.row.kind === "clone" && entry.row.label.toLowerCase() === typed.toLowerCase())) {
        rows.unshift({ group: t("addProject.github"), row: { kind: "clone", label: typed, url: typed, repository: typed, lookup: true, private: false,
          project: projectForRepository(env(), typed) } });
      }
      return rows;
    },
    repository: (value) => [{ group: t("addProject.repository"), row: { kind: "clone", label: value.repository, url: value.url, repository: value.repository,
      lookup: false, private: false, project: projectForRepository(env(), value.repository) } }],
    remote: (value) => [{ group: t("addProject.repository"), row: { kind: "clone", label: value.url, url: value.url, repository: null, lookup: false, private: false } }],
  };
  const entries = computed(() => (kinds[parsed().kind] as (value: ProjectQuery) => Entry[])(parsed()));
  const byId = computed(() => new Map(entries().map((entry) => [rowId(entry.row), entry.row])));
  const linked = () => {
    const kind = parsed().kind;
    const only = entries()[0]?.row;
    return (kind === "repository" || kind === "remote") && only ? rowId(only) : null;
  };
  const armedId = () => armed() ?? linked();
  const armedRow = () => {
    const id = armedId();
    return id ? byId().get(id) : undefined;
  };
  const target = () => armedRow() ?? (highlighted() ? byId().get(highlighted() ?? "") : undefined);
  const cloneTarget = (row: Clone) => row.repository ?? row.url;
  const destinationOf = (row: Clone) => destination() ?? cloneLocation(cloneTarget(row), env()).path;
  const close = () => {
    if (!run.busy()) addProjectTarget.set(null);
  };
  const finish = (projectId: string) => {
    const envId = env();
    addProjectTarget.set(null);
    newChat({ envId, projectId });
  };
  const addFolder = async (path: string) => {
    const result = await addProjectAt(path, env());
    if (!result.ok || !result.id) error.set(folderFailure(result.code));
    else finish(result.id);
  };
  const create = async (row: Extract<Row, { kind: "create" }>) => {
    const result = await createNamedProject(env(), row.name, row.path ?? undefined);
    if (!result.projectId) {
      error.set(createFailure(result.reason, result.error));
      return;
    }
    if (result.commitError) {
      const reason = result.commitReason;
      showToast(() => t("new.projectCommitFailed"), {
        tone: "error",
        detail: () => reason === "git_identity_missing" ? t("new.projectGitIdentity") : failureText(result.commitError),
      });
    }
    finish(result.projectId);
  };
  const clone = async (row: Clone) => {
    const envId = env();
    let url = row.url;
    if (row.lookup && row.repository) {
      const lookup = await lookupSourceRepository(envId, row.repository);
      if (!lookup.repository) {
        error.set(repositoryFailure(lookup.reason));
        return;
      }
      url = lookup.repository.sshUrl;
    }
    const path = destinationOf(row).trim();
    const result = await cloneProject(envId, url, path, leafOf(path));
    if (!result.ok || !result.id) {
      error.set(cloneFailure(result));
      return;
    }
    const { host, segments: [owner, name, ...rest] } = remotePath(row.repository ?? url);
    if (host?.toLowerCase() === "github.com" && owner && name && !rest.length) {
      accessChecks.set(`${envId}/${result.id}`, { envId, owner, repository: `${owner}/${name.replace(/\.git$/, "")}` });
      afterClone(workspaces());
    }
    finish(result.id);
  };
  const run = task(async (row: Row) => {
    error.set(null);
    const project = existing(row);
    if (project) {
      finish(project.projectId);
      return;
    }
    const actions: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => Promise<void> | void } = {
      folder: (value) => addFolder(value.path),
      here: (value) => addFolder(value.path),
      create,
      clone,
      signin: () => {
        addProjectTarget.set(null);
        openSettings("source-control");
      },
    };
    try {
      await (actions[row.kind] as (value: Row) => Promise<void> | void)(row);
    } catch {
      error.set(failureText(null));
    }
  });
  const choose = (row: Row) => {
    if (row.kind === "clone" && !existing(row) && armedId() !== rowId(row)) {
      armed.set(rowId(row));
      destination.set(null);
      editing.set(false);
      return;
    }
    void run(row);
  };
  const navigate = (path: string) => {
    debounce.cancel();
    query.set(path);
    settled.set(path);
  };
  const items = (): CommandItem[] => entries().map((entry) => ({
    id: rowId(entry.row),
    label: rowLabel(entry.row, env()),
    group: entry.group,
    disabled: !live(),
  }));
  const emptyText = () => {
    if (!live()) return t("failure.disconnected");
    return parsed().kind === "owner" ? t("addProject.noRepositories") : t("addProject.noFolders");
  };
  const upButton = () => (
    <If when={up()}>
      {(parent) => <IconButton icon="arrow-left" size={20} iconSize={14} label={t("addProject.up")} testID="add-project-up" onPress={() => navigate(parent())} />}
    </If>
  );
  const render = (row: Row): JSX.Element => {
    const added = () => existing(row) ? t("addProject.added") : undefined;
    const views: { [K in Row["kind"]]: (value: Extract<Row, { kind: K }>) => JSX.Element } = {
      folder: (value) => (
        <PickerRow testID={`add-project-folder-${value.name}`} icon="folder" label={value.name}
          detail={added() ?? (value.repository ? t("addProject.git") : undefined)}
          trailing={<IconButton icon="chevron-right" size={20} iconSize={14} label={t("addProject.into", { name: value.name })}
            testID={`add-project-into-${value.name}`} onPress={() => navigate(value.into)} />} />
      ),
      here: () => <PickerRow testID="add-project-here" icon="folder-open" label={t("addProject.thisFolder")} detail={added()} />,
      create: (value) => (
        <PickerRow testID="add-project-create" icon="workspace-add" label={t("addProject.create", { name: value.name })}
          detail={t("addProject.createIn", { path: value.where })} />
      ),
      clone: (value) => (
        <PickerRow testID={`add-project-clone-${value.label}`} icon="branch" label={value.label}
          detail={added() ?? (value.private ? t("addProject.private") : undefined)} checked={armedId() === rowId(value)} />
      ),
      signin: () => <PickerRow testID="add-project-signin" icon="alert-circle" label={rowLabel(row, env())} tone="3" />,
    };
    return (views[row.kind] as (value: Row) => JSX.Element)(row);
  };
  const destinationField = (row: Clone) => (
    <If when={editing()} else={
      <Button testID="add-project-destination-edit" size="small" label={t("addProject.putIn", { path: destinationOf(row) })}
        onPress={() => { destination.set(destinationOf(row)); editing.set(true); }} />
    }>
      <View class="min-w-0 flex-1 flex-row">
        <TextField testID="add-project-destination" label={t("clone.destination")} placeholder={t("clone.pathPlaceholder")} value={destinationOf(row)}
          width="full" mono autoFocus submitOnly disabled={run.busy()} onEdit={(value) => { destination.set(value); error.set(null); }}
          onCommit={() => void run(row)} />
      </View>
    </If>
  );
  const footerStart = () => {
    const row = armedRow();
    if (error()) return <StatusLine status={errorStatus(error(), { testID: "add-project-error" })} />;
    if (row?.kind === "clone" && !existing(row)) return destinationField(row);
    if (choosesFolderNatively(env())) {
      return <Button testID="add-project-choose" size="small" label={t("addProject.chooseFolder")} onPress={() => { addProjectTarget.set(null); pickProject(env()); }} />;
    }
    return <View />;
  };
  return (
    <CommandPalette
      open
      testID="add-project"
      listTestID="add-project-search"
      items={items()}
      query={query()}
      filterable={false}
      loading={query() !== settled() || folders.loading() || repositories.loading()}
      placeholder={t("addProject.placeholder")}
      accessibilityLabel={t("new.addProject")}
      header={
        <View class="h-11 flex-row items-center gap-2 border-b border-line-1 pl-3.5 pr-2">
          <Txt weight="semibold" grow lines={1}>{t("new.addProject")}</Txt>
          <MachineMenu envId={env()} onChoose={(envId) => env.set(envId)} onPair={() => { addProjectTarget.set(null); openPairDialog(); }} />
        </View>
      }
      empty={
        <View class="items-center gap-1">
          {upButton()}
          <Txt tone="3">{emptyText()}</Txt>
        </View>
      }
      footer={
        <>
          <View class="min-w-0 flex-1 flex-row items-center">{footerStart()}</View>
          <Button testID="add-project-submit" variant="solid" size="small" label={target() ? actionLabel(target() as Row) : t("addProject.action.add")}
            disabled={!target() || !live() || run.busy()} busy={run.busy()} onPress={() => {
              const row = target();
              if (row) void run(row);
            }} />
        </>
      }
      renderGroup={(group) => (
        <View class="min-w-0 flex-row items-center gap-1">
          <If when={group.heading === directory()}>{upButton()}</If>
          <Txt size="small" tone="3" lines={1} middle shrink>{group.heading}</Txt>
        </View>
      )}
      onOpenChange={(open) => { if (!open) close(); }}
      onQueryChange={(value) => query.set(value)}
      onHighlightChange={(id) => highlighted.set(id)}
      renderItem={(entry) => {
        const row = byId().get(entry.id);
        return row ? render(row) : <View />;
      }}
      onSelect={(id) => {
        const row = byId().get(id);
        if (row) choose(row);
      }}
    />
  );
}
