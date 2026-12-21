import { computed, resource, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName, shortPath } from "../../shared/names";
import { environmentOf, isOnline, workspacesIn } from "../../store/session";
import { browseFolders, pickLocalFolder } from "../../store/threads";
import type { FolderBrowseView, TrackedFolderView } from "../../store/types";
import { Button } from "../../ui/Button";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Spinner } from "../../ui/motion";
import { errorStatus, StatusLine } from "../../ui/Status";
import { SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { focusRing } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { choosesFolderNatively } from "./actions";
import { PickerRow } from "./ProjectPicker";
import { folderOf, isPathQuery, leafOf, workspaceLookup } from "./projectQuery";

const SEARCH_DELAY = 200;
const SLOW_AFTER = 3000;
const LIST_HEIGHT = 264;
const CRUMBS_SHOWN = 3;
const HIDDEN_CRUMBS = "…";
const TRACKED_FOLDERS_MAX = 128;
const SKELETON_WIDTHS = ["w-[92px]", "w-[64px]", "w-[120px]", "w-[78px]", "w-[104px]", "w-[56px]"];

export type FolderChoice = {
  envId: string;
  start: string;
  title: string;
  confirm: string;
  leaf?: string;
  onChoose: (path: string) => string | void;
};

export const trimSlash = (path: string) => path.replace(/[\\/]+$/, "") || "/";
export const samePath = (a: string, b: string) => trimSlash(shortPath(a)) === trimSlash(shortPath(b));
const within = (path: string, root: string) => {
  const inner = trimSlash(shortPath(path));
  const outer = trimSlash(shortPath(root));
  return inner === outer || inner.startsWith(`${outer}/`);
};

export function trackFolder(folders: TrackedFolderView[], root: string | null, path: string): TrackedFolderView[] | string {
  if (root && within(path, root)) return t("addProject.extraInside");
  if (folders.some((folder) => samePath(folder.path, path))) return t("addProject.extraAdded");
  if (folders.length >= TRACKED_FOLDERS_MAX) return t("addProject.extraFull");
  return [...folders, { path, name: leafOf(path) || path }];
}
export const listPath = (dir: string) => (dir === "~" || /[\\/]$/.test(dir) ? dir : `${dir}/`);

type Place = { dir: string; filter: string; typed: string | null };
type Listing = { key: string; view: FolderBrowseView };

function placeOf(text: string, dir: string): Place {
  const typed = text.trim();
  if (!isPathQuery(typed)) return { dir, filter: typed, typed: null };
  const whole = trimSlash(typed);
  const ends = typed === "~" || /[\\/]$/.test(typed);
  return { dir: ends ? whole : folderOf(whole) || "/", filter: ends ? "" : leafOf(whole), typed: whole };
}

function crumbsOf(path: string): { label: string; path: string }[] {
  const short = shortPath(path);
  const home = short === "~" || short.startsWith("~/");
  const parts = short.split("/").filter(Boolean).slice(home ? 1 : 0);
  const root = home ? "~" : "/";
  const crumbs = [{ label: root, path: root }];
  parts.forEach((part, index) => {
    crumbs.push({ label: part, path: `${home ? "~/" : "/"}${parts.slice(0, index + 1).join("/")}` });
  });
  return crumbs;
}

function Crumbs(props: { path: string; onGo: (path: string) => void }) {
  const crumbs = () => crumbsOf(props.path);
  const shown = () => {
    const all = crumbs();
    return all.length > CRUMBS_SHOWN + 1 ? [all[0], null, ...all.slice(-CRUMBS_SHOWN)] : all;
  };
  const parent = () => crumbs().at(-2);
  return (
    <View class="h-9 min-w-0 flex-row items-center gap-0.5 border-b border-line-1 px-2">
      <IconButton icon="arrow-up" size={24} iconSize={14} label={t("addProject.up")} testID="folder-chooser-up" disabled={!parent()}
        onPress={() => {
          const up = parent();
          if (up) props.onGo(up.path);
        }} />
      <Each of={shown()} key={(crumb) => crumb?.path ?? "…"}>
        {(crumb, index) => (
          <View class="min-w-0 flex-row items-center gap-0.5" classList={{ shrink: index() > 0 }}>
            <If when={index() > 0}><Icon name="chevron-right" size={12} tone="4" /></If>
            <If when={crumb()} else={<Txt size="small" tone="3">{HIDDEN_CRUMBS}</Txt>}>
              {(place) => {
                const current = () => place().path === crumbs().at(-1)?.path;
                return (
                  <View role="button" focusable testID={`folder-chooser-crumb-${place().label}`} accessibilityLabel={place().label}
                    class={`h-6 min-w-0 flex-row items-center rounded-(--radius-compact) px-1 hover:bg-surface-2 ${focusRing}`} onPress={() => props.onGo(place().path)}>
                    <Txt size="small" tone={current() ? "1" : "3"} weight={current() ? "medium" : "normal"} lines={1} shrink>{place().label}</Txt>
                  </View>
                );
              }}
            </If>
          </View>
        )}
      </Each>
    </View>
  );
}

function Skeleton() {
  return (
    <View class="gap-1 p-1">
      <Each of={SKELETON_WIDTHS} key={(width) => width}>
        {(width) => (
          <View class="h-8 flex-row items-center gap-2 px-2">
            <SkeletonIcon />
            <SkeletonBar class={`h-2.5 ${width()}`} fill="soft" />
          </View>
        )}
      </Each>
    </View>
  );
}

function State(props: { icon?: "alert-circle"; text: string; detail?: string; onRetry?: () => void }) {
  return (
    <View class="flex-1 items-center justify-center gap-1.5 px-6">
      <If when={props.icon}>{(icon) => <Icon name={icon()} size={16} tone="3" />}</If>
      <Txt tone="2">{props.text}</Txt>
      <If when={props.detail}>{(detail) => <Txt size="small" tone="3">{detail()}</Txt>}</If>
      <If when={props.onRetry}>{(retry) => <Button size="small" label={t("addProject.retry")} testID="folder-chooser-retry" onPress={retry()} />}</If>
    </View>
  );
}

export function FolderBrowser(props: {
  envId: string;
  start: string;
  onTarget: (path: string | null) => void;
  onChoose: (path: string) => void;
  onCancel: () => void;
}) {
  const dir = signal(props.start);
  const query = signal("");
  const settled = signal("");
  const highlighted = signal<string | null>(null);
  const slow = signal(false);
  const debounce = pending();
  const slowTimer = pending();
  watch(query, (value) => {
    if (value !== settled()) debounce.after(SEARCH_DELAY, () => settled.set(value));
    return debounce.cancel;
  });
  const place = computed(() => placeOf(settled(), dir()));
  const online = () => isOnline(props.envId);
  const key = computed(() => JSON.stringify([props.envId, place().dir]));
  const listing = resource(() => (online() ? key() : null), async (source): Promise<Listing> => {
    const [envId, path] = JSON.parse(source) as [string, string];
    return { key: source, view: await browseFolders(envId, listPath(path)) };
  });
  const loaded = () => {
    const value = listing();
    return value && value.key === key() ? value.view : undefined;
  };
  watch(() => online() && !loaded(), (waiting) => {
    slow.set(false);
    if (waiting) slowTimer.after(SLOW_AFTER, () => slow.set(true));
    return slowTimer.cancel;
  });
  const projects = computed(() => workspaceLookup(workspacesIn(props.envId)));
  const entries = computed(() => {
    const filter = place().filter.toLowerCase();
    const hidden = filter.startsWith(".");
    return (loaded()?.entries ?? []).filter((entry) =>
      (hidden || !entry.name.startsWith(".")) && entry.name.toLowerCase().includes(filter));
  });
  const byPath = computed(() => new Map(entries().map((entry) => [entry.fullPath, entry])));
  const current = () => loaded()?.parentPath ?? place().dir;
  const target = computed(() => {
    const view = loaded();
    if (!view) return null;
    if (view.error) return place().typed;
    return view.parentPath ?? null;
  });
  watch(target, (path) => props.onTarget(path));
  const go = (path: string) => {
    debounce.cancel();
    dir.set(path);
    query.set("");
    settled.set("");
  };
  const items = (): CommandItem[] => entries().map((entry) => ({ id: entry.fullPath, label: entry.name }));
  const overlay = (): JSX.Element | null => {
    if (!online()) return <State icon="alert-circle" text={t("failure.disconnected")} />;
    if (!loaded()) {
      return (
        <View class="flex-1">
          <If when={slow()}>
            <View class="h-8 flex-row items-center gap-2 px-3">
              <Spinner size={14} />
              <Txt size="small" tone="3" grow>{t("addProject.slow")}</Txt>
              <Button size="small" label={t("addProject.retry")} testID="folder-chooser-retry" onPress={() => listing.refetch()} />
            </View>
          </If>
          <Skeleton />
        </View>
      );
    }
    if (loaded()?.error) {
      return <State icon="alert-circle" text={t("addProject.readFailed")} detail={place().typed ? t("addProject.typePath") : undefined}
        onRetry={() => listing.refetch()} />;
    }
    if (!entries().length) return <State text={place().filter ? t("addProject.noMatch") : t("addProject.noFolders")} />;
    return null;
  };
  const row = (path: string): JSX.Element => {
    const entry = byPath().get(path);
    if (!entry) return <View />;
    const added = () => projects().folder(entry.fullPath) ? t("addProject.added") : undefined;
    return (
      <PickerRow testID={`folder-chooser-row-${entry.name}`} icon="folder" label={entry.name}
        detail={added() ?? (entry.repository ? t("addProject.git") : undefined)}
        trailing={
          <If when={highlighted() === path} else={<Icon name="chevron-right" size={14} tone="4" />}>
            <Button size="small" label={t("addProject.pick")} testID={`folder-chooser-pick-${entry.name}`} onPress={() => props.onChoose(entry.fullPath)} />
          </If>
        } />
    );
  };
  return (
    <View testID="folder-chooser" class="relative min-w-0 overflow-hidden rounded-(--radius-card) border border-line-1">
      <CommandPalette
        open
        anchored
        listTestID="folder-chooser-search"
        items={items()}
        query={query()}
        filterable={false}
        listHeight={LIST_HEIGHT}
        loading={query() !== settled() || (online() && !loaded())}
        placeholder={t("addProject.filter")}
        accessibilityLabel={t("addProject.folders")}
        header={<Crumbs path={current()} onGo={go} />}
        empty={<View />}
        renderItem={(entry) => row(entry.id)}
        onHighlightChange={(id) => highlighted.set(id)}
        onQueryChange={(value) => query.set(value)}
        onSelect={go}
        onOpenChange={(open) => { if (!open) props.onCancel(); }}
      />
      <If when={overlay()}>
        {(shown) => <View class="absolute inset-x-0 bottom-0 bg-raised" style={{ height: LIST_HEIGHT }}>{shown()}</View>}
      </If>
    </View>
  );
}

export function TrackedFolderLine(props: { folder: TrackedFolderView; testID: string; disabled?: boolean; onRemove: () => void }) {
  return (
    <View class="h-7 min-w-0 flex-row items-center gap-2 rounded-(--radius-row) bg-surface-1 pl-[9px] pr-0.5" testID={props.testID}>
      <Icon name="folder" size={14} tone="3" />
      <Txt lines={1} middle grow>{shortPath(props.folder.path)}</Txt>
      <IconButton icon="close" size={24} iconSize={14} label={t("addProject.removeExtra", { name: props.folder.name })} testID={`${props.testID}-remove`}
        disabled={props.disabled} onPress={props.onRemove} />
    </View>
  );
}

export function MachineLabel(props: { envId: string }) {
  return (
    <View class="min-w-0 flex-row items-center gap-1.5">
      <EnvIndicator envId={props.envId} />
      <Txt size="small" tone="2" lines={1} shrink>{environmentName(environmentOf(props.envId), props.envId)}</Txt>
    </View>
  );
}

export function folderChooser(choice: () => FolderChoice | null, back: () => void) {
  const target = signal<string | null>(null);
  const note = signal<string | null>(null);
  const opened = signal(0);
  watch(choice, () => {
    target.set(null);
    opened.update((count) => count + 1);
  });
  watch(target, () => note.set(null));
  const choose = (path = target()) => {
    const current = choice();
    if (!current || !path) return;
    note.set(current.onChoose(path) || null);
  };
  const finder = async () => {
    const current = choice();
    if (!current) return;
    const path = await pickLocalFolder(current.title);
    if (path) choose(path);
  };
  return {
    title: () => choice()?.title ?? "",
    meta: () => <If when={choice()}>{(current) => <MachineLabel envId={current().envId} />}</If>,
    body: () => (
      <Each of={[opened()]} key={String}>
        {() => (
          <If when={choice()}>
            {(current) => <FolderBrowser envId={current().envId} start={current().start} onTarget={(path) => target.set(path)}
              onChoose={(path) => choose(path)} onCancel={back} />}
          </If>
        )}
      </Each>
    ),
    status: () => (
      <If when={!note()} else={<StatusLine status={errorStatus(note(), { testID: "folder-chooser-note" })} />}>
      <If when={target()}>
        {(path) => (
          <View class="min-w-0 flex-1 flex-row items-center gap-1.5" testID="folder-chooser-target">
            <Icon name="folder-open" size={14} tone="3" />
            <Txt size="small" tone="2" lines={1} middle shrink>
              {choice()?.leaf ? `${shortPath(path())}/${choice()?.leaf}` : shortPath(path())}
            </Txt>
          </View>
        )}
      </If>
      </If>
    ),
    actions: () => (
      <>
        <If when={choice() && choosesFolderNatively(choice()?.envId ?? "")}>
          <Button label={t("addProject.finder")} testID="folder-chooser-finder" onPress={() => void finder()} />
        </If>
        <Button variant="solid" label={choice()?.confirm ?? ""} testID="folder-chooser-choose" disabled={!target()} onPress={() => choose()} />
      </>
    ),
    submit: () => choose(),
  };
}

export function FolderChooserDialog(props: { choice: FolderChoice | null; onClose: () => void }) {
  const chooser = folderChooser(() => props.choice, props.onClose);
  return (
    <Dialog open={props.choice !== null} testID="folder-chooser-dialog" title={chooser.title()} meta={chooser.meta()}
      dismissLabel={t("common.cancel")} status={chooser.status()} actions={chooser.actions()} onSubmit={chooser.submit}
      onOpenChange={(open) => { if (!open) props.onClose(); }}>
      {chooser.body()}
    </Dialog>
  );
}
