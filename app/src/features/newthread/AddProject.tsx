import { computed, resource, signal, View, type InputRef, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { later, pending } from "../../lib/timers";
import { openSettings } from "../../shared/dialogs";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { failureText } from "../../shared/failures";
import { environmentName, machineName, shortPath } from "../../shared/names";
import { machineKeywords } from "../../shared/machineSearch";
import { canWriteSourceControlIn, environmentOf, environments, hasPermission, isOnline, projectKey, workspaces, workspacesIn } from "../../store/session";
import { addProjectAt, browseFolders, cloneProject, createNamedProject, lookupSourceRepository, searchSourceRepositories } from "../../store/threads";
import type { ActionResult, ProjectView, TrackedFolderView } from "../../store/types";
import { GitHubLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { corner } from "../../ui/control";
import { Dialog, DialogField } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { contextTriggerFrame } from "../../ui/Menu";
import { PickField } from "../../ui/PickField";
import { Popover, popoverMargin } from "../../ui/Popover";
import { Segmented } from "../../ui/Segmented";
import { errorStatus, StatusLine } from "../../ui/Status";
import { CapsuleControls, focusRing, contextFill } from "../../ui/styles";
import { TextField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { openAddMachine } from "../environments/actions";
import { closeSettings } from "../settings/navigation";
import { newChat } from "../sidebar/actions";
import { addProjectTarget, folderFailure, type ProjectSource, type ProjectTarget } from "./actions";
import { checkAppAccess, watchAppAccess, type AccessCheck } from "./appAccess";
import { folderChooser, listPath, trackFolder, TrackedFolderLine, trimSlash, type FolderChoice } from "./FolderChooser";
import { readOnlyReason } from "./ProjectMachines";
import { PickerRow } from "./PickerRow";
import { checkoutKey, classifyProjectQuery, cloneLocation, folderOf, githubCloneUrl, leafOf, projectBase, remotePath, workspaceLookup } from "./projectQuery";
import { logProblem } from "../../lib/problems";

const SEARCH_DELAY = 200;
const PATH_SEPARATOR = "/";

type Repo = { label: string; url: string; repository: string | null; lookup: boolean; private: boolean };
type Purpose = "work" | "dest" | "extra";
type Primary = { label: string; run?: () => Promise<void> | void };

const placeName = (envId: string) => machineName(environmentOf(envId));
const canAdd = (id: string) => hasPermission(id, "operate");
const slug = (text: string) => text.trim().replace(/[\\/:\s]+/g, "-");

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

const accessChecks = new Map<string, AccessCheck>();

function afterClone(projects: ProjectView[]) {
  if (!accessChecks.size) return;
  for (const project of projects) {
    const target = accessChecks.get(projectKey(project));
    const phase = project.cloneStatus?.phase;
    if (!target || !phase || phase === "running") continue;
    accessChecks.delete(projectKey(project));
    if (phase === "done") void checkAppAccess(projectKey(project), target);
  }
}

export function AddProjectHost() {
  watch(workspaces, afterClone);
  watchAppAccess();
  return <If when={addProjectTarget()}>{(target) => <AddProject {...target()} />}</If>;
}

function MachineMenu(props: { envId: string; destinations?: readonly string[]; field?: boolean; onChoose: (envId: string) => void; onPair: () => void }) {
  const open = signal(false);
  const query = signal("");
  const capsule = CapsuleControls();
  let pairing = false;
  const machines = () => environments().filter((env) => !props.destinations || props.destinations.includes(env.envId))
    .sort((a, b) => Number(isOnline(b.envId)) - Number(isOnline(a.envId)));
  const items = (): CommandItem[] => machines().map((env) => ({ id: env.envId, label: machineName(env),
    keywords: [...machineKeywords(env.advertisedLabel), environmentName(env)], disabled: !canAdd(env.envId), checked: env.envId === props.envId }));
  return (
    <Popover open={open()} placement="bottom" align={props.field ? "start" : "end"} size="medium" picker margin={popoverMargin()} onOpenChange={(value) => { open.set(value); query.set(""); }}
      onClose={() => {
        if (!pairing) return;
        pairing = false;
        later(0, props.onPair);
      }} trigger={
      <If when={props.field} else={
        <View testID="add-project-machine" accessibilityLabel={t("addProject.machine")}
          class={`${contextTriggerFrame(capsule)} ${contextFill}`}>
          <EnvIndicator envId={props.envId} size={16} />
          <Txt size="small" tone="2" lines={1} shrink>{placeName(props.envId)}</Txt>
          <Icon name="chevron-down" size={12} tone="3" />
        </View>
      }>
        <PickField leading={<EnvIndicator envId={props.envId} size={16} />} testID="add-project-machine" text={placeName(props.envId)} placeholder=""
          onPress={() => open.set(true)} />
      </If>
    }>
      <If when={open()}>
        <View>
          <CommandPalette open anchored testID="add-project-machines" listTestID="add-project-machine-list" items={items()} query={query()}
            placeholder={t("addProject.searchMachines")} accessibilityLabel={t("addProject.machine")}
            empty={<Txt tone="3">{t("new.noMatchingMachines")}</Txt>}
            action={props.destinations ? undefined : { icon: "plus", label: t("remote.add"), testID: "add-project-pair", onPress: () => { pairing = true; open.set(false); } }}
            onOpenChange={(value) => { if (!value) open.set(false); }}
            onQueryChange={(value) => query.set(value)}
            renderItem={(entry) => (
              <PickerRow testID={`add-project-machine-${entry.id}`} leading={<EnvIndicator envId={entry.id} size={16} tip />} label={entry.label}
                detail={readOnlyReason(entry.id)} tone={canAdd(entry.id) ? "1" : "3"} checked={entry.checked} />
            )}
            onSelect={(id) => { open.set(false); props.onChoose(id); }} />
        </View>
      </If>
    </Popover>
  );
}

function Hint(props: { tone: "error" | "neutral"; text: string; action?: { label: string; testID: string; onPress: () => void }; testID: string }) {
  return (
    <View class="min-w-0 flex-row items-center gap-1.5" testID={props.testID}>
      <Icon name={props.tone === "error" ? "alert-circle" : "info"} size={14} tone={props.tone === "error" ? "destructive" : "3"} />
      <Txt size="small" tone={props.tone === "error" ? "destructive" : "3"} lines={2} shrink>{props.text}</Txt>
      <If when={props.action}>
        {(action) => (
          <View role="button" focusable testID={action().testID} accessibilityLabel={action().label} class={`${corner.glyph} ${focusRing}`} onPress={action().onPress}>
            <Txt size="small" tone="link" lines={1}>{action().label}</Txt>
          </View>
        )}
      </If>
    </View>
  );
}

function RepositoryPicker(props: { envId: string; repo: Repo | null; existing: (repository: string | null) => ProjectView | undefined; onChoose: (repo: Repo) => void; onSignIn: () => void }) {
  const open = signal(false);
  const query = signal("");
  const settled = signal("");
  const debounce = pending();
  watch(query, (value) => {
    if (value !== settled()) debounce.after(SEARCH_DELAY, () => settled.set(value));
    return debounce.cancel;
  });
  const parsed = computed(() => classifyProjectQuery(settled()));
  const searchText = () => {
    const value = parsed();
    if (value.kind === "owner") return value.query;
    if (value.kind === "name") return value.name;
    return null;
  };
  const results = resource(() => {
    const text = searchText();
    return open() && text && isOnline(props.envId) ? JSON.stringify([props.envId, text]) : null;
  }, (key) => {
    const [envId, text] = JSON.parse(key) as [string, string];
    return searchSourceRepositories(envId, text);
  });
  const repos = computed((): Repo[] | "signin" => {
    const value = parsed();
    if (value.kind === "repository") return [{ label: value.repository, url: value.url, repository: value.repository, lookup: false, private: false }];
    if (value.kind === "remote") return [{ label: value.url, url: value.url, repository: null, lookup: false, private: false }];
    if (value.kind === "browse") return [];
    const found = results();
    if (found?.reason === "unauthenticated" && value.kind === "name") return "signin";
    const list: Repo[] = (found?.repositories ?? []).map((repository) => ({
      label: repository.nameWithOwner, url: repository.sshUrl, repository: repository.nameWithOwner, lookup: false, private: repository.private,
    }));
    const typed = value.kind === "owner" ? value.repository : null;
    if (typed && !list.some((repo) => repo.label.toLowerCase() === typed.toLowerCase())) {
      list.unshift({ label: typed, url: typed, repository: typed, lookup: true, private: false });
    }
    return list;
  });
  const emptyText = () => {
    if (!settled().trim()) return t("addProject.repositoryHint");
    const found = results();
    return found?.error || found?.reason ? repositoryFailure(found.reason) : t("addProject.noRepositories");
  };
  const byId = computed(() => new Map((repos() === "signin" ? [] : repos() as Repo[]).map((repo) => [repo.url, repo])));
  const items = (): CommandItem[] => repos() === "signin"
    ? [{ id: "signin", label: t("addProject.signInNeeded", { env: placeName(props.envId) }) }]
    : (repos() as Repo[]).map((repo) => ({ id: repo.url, label: repo.label }));
  const close = () => {
    open.set(false);
    query.set("");
    settled.set("");
  };
  return (
    <Popover open={open()} placement="bottom" align="start" size="large" picker margin={popoverMargin()} onOpenChange={(value) => { if (value) open.set(true); else close(); }}
      trigger={
        <PickField leading={<GitHubLogo size={16} tone="3" />} testID="add-project-repository" text={props.repo?.label ?? null} placeholder={t("addProject.chooseRepository")}
          tags={props.repo?.private ? [t("addProject.private")] : []} onPress={() => open.set(true)} />
      }>
      <If when={open()}>
        <View>
          <CommandPalette open anchored testID="add-project-repositories" listTestID="add-project-repository-search" items={items()} query={query()}
            filterable={false} skeleton loading={query() !== settled() || results.loading()} placeholder={t("addProject.repositoryPlaceholder")}
            accessibilityLabel={t("addProject.repository")}
            empty={<Txt tone="3">{emptyText()}</Txt>}
            onOpenChange={(value) => { if (!value) close(); }}
            onQueryChange={(value) => query.set(value)}
            renderItem={(entry) => {
              if (entry.id === "signin") return <PickerRow testID="add-project-signin" icon="alert-circle" label={entry.label} tone="3" />;
              const repo = byId().get(entry.id);
              const added = repo && props.existing(repo.repository) ? t("addProject.added") : undefined;
              return <PickerRow testID={`add-project-clone-${entry.label}`} icon="branch" label={entry.label} detail={added ?? (repo?.private ? t("addProject.private") : undefined)} />;
            }}
            onSelect={(id) => {
              if (id === "signin") {
                close();
                props.onSignIn();
                return;
              }
              const repo = byId().get(id);
              close();
              if (repo) props.onChoose(repo);
            }} />
        </View>
      </If>
    </Popover>
  );
}

function AddProject(props: ProjectTarget) {
  const env = signal(props.envId);
  const source = signal<ProjectSource>(props.source);
  const name = signal<string | null>(null);
  const folder = signal<string | null>(null);
  const repo = signal<Repo | null>(props.repository ? {
    label: props.repository, url: githubCloneUrl(props.repository), repository: props.repository, lookup: false, private: false,
  } : null);
  const parent = signal<string | null>(null);
  const leaf = signal<string | null>(null);
  const extras = signal<TrackedFolderView[]>([]);
  const choosing = signal<Purpose | null>(null);
  const error = signal<string | null>(null);
  watch(env, () => {
    folder.set(null);
    parent.set(null);
    extras.set([]);
  });
  watch(() => [source(), env()] as const, () => {
    error.set(null);
  });
  const writable = () => canAdd(env());
  const projects = computed(() => workspaceLookup(workspacesIn(env())));
  const cloneTarget = (value: Repo) => value.repository ?? value.url;
  const repoName = () => {
    const value = repo();
    return value ? cloneLocation(cloneTarget(value), env()).name : "";
  };
  const autoNames: Record<ProjectSource, () => string> = {
    folder: () => leafOf(folder() ?? ""),
    clone: () => placeLeaf().trim(),
    blank: () => "",
  };
  const shownName = () => name() ?? autoNames[source()]();
  const defaultPlace = () => {
    const value = repo();
    if (source() === "clone" && value) return cloneLocation(cloneTarget(value), env()).path;
    return `${projectBase(env())}/${slug(shownName())}`;
  };
  const placeParent = () => parent() ?? folderOf(defaultPlace());
  const placeLeaf = () => leaf() ?? (source() === "clone" ? repoName() : slug(shownName()));
  const place = () => `${trimSlash(placeParent())}/${placeLeaf().trim()}`;
  const siblings = resource(() => {
    if (source() === "folder" || !writable()) return null;
    return JSON.stringify([env(), placeParent()]);
  }, (key) => {
    const [envId, path] = JSON.parse(key) as [string, string];
    return browseFolders(envId, listPath(path));
  });
  const clash = () => {
    const wanted = placeLeaf().trim();
    return wanted ? (siblings()?.entries ?? []).find((entry) => entry.name === wanted) : undefined;
  };
  const freeName = (base: string) => {
    const taken = new Set((siblings()?.entries ?? []).map((entry) => entry.name));
    for (let index = 2; ; index += 1) {
      if (!taken.has(`${base}-${index}`)) return `${base}-${index}`;
    }
  };
  const workingRoot = () => (source() === "folder" ? folder() : place());
  const existingFolder = () => {
    const path = folder();
    return path ? projects().folder(path) : undefined;
  };
  const existingRepo = () => {
    const value = repo();
    const { checkout } = props;
    if (checkout) return workspacesIn(env()).find((project) => checkoutKey(project.repositoryIdentity) === checkout.key);
    return value ? projects().repository(value.repository) : undefined;
  };
  const close = () => {
    if (!run.busy()) addProjectTarget.set(null);
  };
  const finish = (projectId: string) => {
    const envId = env();
    const onReady = props.onReady;
    addProjectTarget.set(null);
    if (props.startsWork) closeSettings();
    if (onReady) onReady(projectId, envId);
    else newChat({ envId, projectId });
  };
  const addFolder = async (path: string) => {
    const result = await addProjectAt(path, env(), name()?.trim() || undefined, extras(), props.checkout?.key);
    if (result.detail === "repository_mismatch") error.set(t("new.checkoutMismatch"));
    else if (props.checkout && result.code === "unknownOp") error.set(t("new.checkoutUpdate"));
    else if (!result.ok || !result.id) error.set(folderFailure(result.code));
    else finish(result.id);
  };
  const create = async () => {
    const result = await createNamedProject(env(), shownName().trim(), place(), extras());
    if (!result.projectId) {
      error.set(createFailure(result.reason, result.error));
      return;
    }
    if (result.commitError) logProblem("Project created without its first commit", result.projectId, result.commitReason ?? result.commitError);
    finish(result.projectId);
  };
  const clone = async () => {
    const value = repo();
    if (!value) return;
    const envId = env();
    let url = value.url;
    if (value.lookup && value.repository) {
      const lookup = await lookupSourceRepository(envId, value.repository);
      if (!lookup.repository) {
        error.set(repositoryFailure(lookup.reason));
        return;
      }
      url = lookup.repository.sshUrl;
    }
    const path = place();
    const result = await cloneProject(envId, url, path, shownName().trim() || leafOf(path), extras());
    if (!result.ok || !result.id) {
      error.set(cloneFailure(result));
      return;
    }
    const { host, segments: [owner, repositoryName, ...rest] } = remotePath(value.repository ?? url);
    if (host?.toLowerCase() === "github.com" && owner && repositoryName && !rest.length) {
      accessChecks.set(`${envId}/${result.id}`, { envId, owner, repository: `${owner}/${repositoryName.replace(/\.git$/, "")}` });
      afterClone(workspaces());
    }
    finish(result.id);
  };
  const open = (project: ProjectView): Primary => ({ label: t("addProject.action.open"), run: () => {
    if (props.checkout && checkoutKey(project.repositoryIdentity) !== props.checkout.key) return error.set(t("new.checkoutMismatch"));
    finish(project.projectId);
  } });
  const primaries: Record<ProjectSource, () => Primary> = {
    folder: () => {
      const found = existingFolder();
      if (found) return open(found);
      const path = folder();
      return { label: props.checkout ? t("addProject.action.add") : t("addProject.action.create"), run: path ? () => addFolder(path) : undefined };
    },
    clone: () => {
      const found = existingRepo();
      if (found) return open(found);
      const taken = clash();
      if (taken?.repository) return { label: t("addProject.action.addExisting"), run: () => addFolder(taken.fullPath) };
      return { label: t("addProject.action.clone"), run: repo() && placeLeaf().trim() && !taken ? clone : undefined };
    },
    blank: () => ({
      label: t("addProject.action.create"),
      run: shownName().trim() && placeLeaf().trim() && !clash() ? create : undefined,
    }),
  };
  const primary = () => primaries[source()]();
  const primaryLabels = () => [
    t("addProject.action.open"), t("addProject.action.add"), t("addProject.action.create"), t("addProject.action.addExisting"), t("addProject.action.clone"),
  ];
  const run = task(async () => {
    const action = primary().run;
    if (!action || !writable()) return;
    error.set(null);
    try {
      await action();
    } catch {
      error.set(failureText(null));
    }
  });
  const addExtra = (path: string) => {
    const next = trackFolder(extras(), workingRoot(), path);
    if (typeof next === "string") return next;
    extras.set(next);
  };
  const chooseTitles: Record<Purpose, () => string> = {
    work: () => t("addProject.chooseWorking"),
    dest: () => (source() === "clone" ? t("addProject.chooseCloneParent") : t("addProject.chooseLocation")),
    extra: () => t("addProject.chooseExtra"),
  };
  const chooseLabels: Record<Purpose, () => string> = {
    work: () => t("addProject.pickHere"),
    dest: () => (source() === "clone" ? t("addProject.cloneHere") : t("addProject.putHere")),
    extra: () => t("addProject.addHere"),
  };
  const starts: Record<Purpose, () => string> = {
    work: () => {
      const path = folder();
      return path ? folderOf(path) || "/" : projectBase(env());
    },
    dest: () => placeParent(),
    extra: () => projectBase(env()),
  };
  const picks: Record<Purpose, (path: string) => string | void> = {
    work: (path) => {
      folder.set(path);
      error.set(null);
    },
    dest: (path) => {
      parent.set(path);
      error.set(null);
    },
    extra: addExtra,
  };
  const choice = computed((): FolderChoice | null => {
    const purpose = choosing();
    if (!purpose) return null;
    return {
      envId: env(),
      start: starts[purpose](),
      title: chooseTitles[purpose](),
      confirm: chooseLabels[purpose](),
      leaf: purpose === "dest" ? placeLeaf().trim() || undefined : undefined,
      onChoose: (path) => {
        const note = picks[purpose](path);
        if (!note) choosing.set(null);
        return note;
      },
    };
  });
  const chooser = folderChooser(choice, () => choosing.set(null));
  const sources = () => [
    { value: "folder" as const, label: t("addProject.source.folder"), icon: "folder-open" as const, testID: "add-project-source-folder" },
    { value: "clone" as const, label: t("addProject.source.clone"), mark: (selected: boolean) => <GitHubLogo size={14} tone={selected ? "1" : "3"} />, testID: "add-project-source-clone" },
    { value: "blank" as const, label: t("addProject.source.blank"), icon: "folder" as const, testID: "add-project-source-blank" },
  ];
  const placeField = (label: string, testID: string, note?: string): JSX.Element => {
    const taken = () => clash();
    const hint = (): JSX.Element | null => {
      const entry = taken();
      if (!entry) return null;
      if (entry.repository && source() === "clone") {
        return <Hint tone="neutral" testID="add-project-place-hint" text={t("addProject.placeRepository", { path: shortPath(entry.fullPath) })} />;
      }
      const alternative = freeName(placeLeaf().trim());
      return <Hint tone="error" testID="add-project-place-hint" text={t("addProject.placeTaken")}
        action={{ label: t("addProject.useName", { name: alternative }), testID: "add-project-place-free", onPress: () => leaf.set(alternative) }} />;
    };
    return (
      <DialogField label={label} testID={testID} hint={note}>
        <View class="min-w-0 flex-1 gap-1.5">
          <View class="min-w-0 flex-row items-center gap-1.5">
            <PickField icon="folder" testID="add-project-place" text={shortPath(placeParent())} placeholder="" onPress={() => choosing.set("dest")} />
            <Txt tone="4">{PATH_SEPARATOR}</Txt>
            <TextField testID="add-project-leaf" label={t("addProject.leaf")} placeholder={t("addProject.leaf")} value={placeLeaf()} width="small"
              onEdit={(value) => { leaf.set(value); error.set(null); }} />
          </View>
          <If when={hint()}>{(shown) => shown()}</If>
        </View>
      </DialogField>
    );
  };
  const sourceRows: Record<ProjectSource, () => JSX.Element> = {
    folder: () => (
      <DialogField label={t("addProject.folder")} testID="add-project-folder-field">
        <View class="min-w-0 flex-1 gap-1.5">
          <PickField icon="folder" testID="add-project-folder" text={folder() ? shortPath(folder() ?? "") : null} placeholder={t("addProject.chooseFolder")}
            tags={existingFolder() ? [t("addProject.added")] : []} onPress={() => choosing.set("work")} />
          <If when={existingFolder()}>
            <Hint tone="neutral" testID="add-project-folder-hint" text={t("addProject.folderAdded")} />
          </If>
        </View>
      </DialogField>
    ),
    clone: () => (
      <>
        <DialogField label={t("addProject.repository")} testID="add-project-repository-field">
          <View class="min-w-0 flex-1 gap-1.5">
            <RepositoryPicker envId={env()} repo={repo()} existing={(repository) => projects().repository(repository)}
              onChoose={(value) => { repo.set(value); leaf.set(null); parent.set(null); error.set(null); }}
              onSignIn={() => { addProjectTarget.set(null); openSettings("git"); }} />
            <If when={existingRepo()}>
              <Hint tone="neutral" testID="add-project-repository-hint" text={t("addProject.repositoryAdded")} />
            </If>
          </View>
        </DialogField>
        <If when={!existingRepo()}>{placeField(t("clone.destination"), "add-project-clone-into")}</If>
      </>
    ),
    blank: () => placeField(t("addProject.location"), "add-project-location"),
  };
  let nameField: InputRef | undefined;
  const canClone = () => !!props.repository && canWriteSourceControlIn(env());
  const form = () => (
    <>
      <Segmented fill label={t("addProject.source")} testID="add-project-source" value={source()} options={sources()}
        onChange={(value) => { source.set(value); nameField?.focus(); }} />
      <DialogField label={t("addProject.name")} testID="add-project-name-field">
        <TextField testID="add-project-name" label={t("addProject.name")} placeholder={t("addProject.namePlaceholder")} value={shownName()} width="full"
          autoFocus inputRef={(ref) => { nameField = ref; }} onEdit={(value) => { name.set(value); error.set(null); }} />
      </DialogField>
      {sourceRows[source()]()}
      <DialogField label={t("addProject.extra")} testID="add-project-extra-field">
        <View class="min-w-0 flex-1 gap-1.5">
          <Each of={extras()} key={(extra) => extra.path}>
            {(extra, index) => (
              <TrackedFolderLine folder={extra()} testID={`add-project-extra-${index()}`}
                onRemove={() => extras.update((list) => list.filter((item) => item.path !== extra().path))} />
            )}
          </Each>
          <View class="flex-row">
            <Button size="small" variant="ghost" icon="plus" label={t("addProject.addExtra")} testID="add-project-extra-add"
              tooltip={<Tip label={t("addProject.extraTip")} placement="top" />}
              onPress={() => choosing.set("extra")} />
          </View>
        </View>
      </DialogField>
    </>
  );
  const checkoutForm = (repository: string) => (
    <>
      <DialogField label={t("addProject.machine")}>
        <If when={fixedMachine()} else={machineMenu(true)}>
          <View testID="add-project-machine-fixed" class="min-w-0 flex-1 flex-row items-center gap-2">
            <EnvIndicator envId={env()} size={16} />
            <Txt lines={1} shrink middle>{placeName(env())}</Txt>
          </View>
        </If>
      </DialogField>
      <If when={source() === "clone"} else={
        <DialogField label={t("addProject.folder")} testID="add-project-folder-field" hint={t("new.findCheckout", { repo: repository })}>
          <PickField icon="folder" testID="add-project-folder" text={folder() ? shortPath(folder() ?? "") : null} placeholder={t("addProject.chooseFolder")}
            onPress={() => choosing.set("work")} />
        </DialogField>
      }>
        {placeField(t("clone.destination"), "add-project-clone-into", t("new.checkoutHint", { repo: repository }))}
      </If>
      <If when={canClone()}>
        <DialogField label="">
          <Button size="small" variant="ghost" icon={source() === "clone" ? "folder-open" : "branch"} testID="add-checkout-source"
            label={source() === "clone" ? t("new.checkoutUseFolder") : t("new.checkoutClone")} labels={[t("new.checkoutUseFolder"), t("new.checkoutClone")]}
            onPress={() => source.set(source() === "clone" ? "folder" : "clone")} />
        </DialogField>
      </If>
    </>
  );
  const statusLine = () => {
    if (!isOnline(env())) return <StatusLine status={errorStatus(t("addProject.offline", { env: placeName(env()) }), { testID: "add-project-offline" })} />;
    if (!writable()) return <StatusLine status={errorStatus(t("failure.insufficientScope"), { testID: "add-project-denied" })} />;
    if (error()) return <StatusLine status={errorStatus(error(), { testID: "add-project-error" })} />;
    return undefined;
  };
  const chooseMachine = (id: string) => {
    if (run.busy() || id === env()) return;
    env.set(id);
    if (props.checkout) source.set(canClone() ? "clone" : "folder");
  };
  const fixedMachine = () => props.destinations?.length === 1;
  const machineMenu = (field: boolean) => (
    <MachineMenu field={field} envId={env()} destinations={props.destinations} onChoose={chooseMachine}
      onPair={() => { addProjectTarget.set(null); openAddMachine(); }} />
  );
  const title = () => props.checkout ? t("new.addCheckoutTitle", { name: props.checkout.name }) : t("addProject.title");
  const machine = () => {
    if (props.checkout || environments().length < 2) return undefined;
    return fixedMachine() ? <Txt tone="3" shrink lines={1}>{placeName(env())}</Txt> : machineMenu(false);
  };
  const formActions = () => (
    <Button testID="add-project-submit" variant="solid" label={primary().label} labels={primaryLabels()} disabled={!primary().run || !writable() || run.busy()} busy={run.busy()}
      onPress={() => void run()} />
  );
  return (
    <Dialog
      open
      testID="add-project"
      title={choice() ? chooser.title() : title()}
      meta={choice() ? chooser.meta() : machine()}
      dismissLabel={choice() ? t("addProject.back") : t("common.cancel")}
      dismissTestID={choice() ? "folder-chooser-back" : "dialog-close"}
      busy={run.busy()}
      sticky={choice() !== null || Boolean(folder() || repo() || extras().length)}
      status={choice() ? chooser.status() : statusLine()}
      actions={choice() ? chooser.actions() : formActions()}
      onSubmit={() => (choice() ? chooser.submit() : void run())}
      onOpenChange={(value) => {
        if (value) return;
        if (choice()) choosing.set(null);
        else close();
      }}
    >
      <If when={choice()} else={
        <If when={props.checkout} else={form()}>{(checkout) => checkoutForm(props.repository ?? checkout().key)}</If>
      }>{chooser.body()}</If>
    </Dialog>
  );
}
