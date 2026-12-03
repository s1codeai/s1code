import { Image, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, openThread, projectOf, threads, type ItemView, type PlanEntryView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { openToolInWorkbench, pinChild, pinnedChild, selectedTool, unpinChild, workbenchTab } from "../shell/state";
import { DiffBlock } from "./DiffBlock";
import { relativePath } from "./paths";
import { CodeText, CommandOutput, ToolDetail } from "./ToolDetail";

export type ToolKind = "terminal" | "diff" | "search" | "fetch" | "image" | "plan" | "delegation" | "structured";

export function toolKind(item: ItemView): ToolKind {
  switch (item.kind) {
    case "execCommand":
      return "terminal";
    case "editDiff":
      return "diff";
    case "readSearch":
      return "search";
    case "plan":
      return "plan";
    case "delegation":
      return "delegation";
    default:
      if (item.images.length > 0) return "image";
      if (item.action === "fetch") return "fetch";
      return "structured";
  }
}

function isLarge(item: ItemView): boolean {
  switch (toolKind(item)) {
    case "terminal":
      return item.omittedBytes > 0;
    case "diff":
      return item.hunks.reduce((total, hunk) => total + hunk.lines.length, 0) > 40;
    case "search":
      return item.locations.length > 8;
    default:
      return item.preview.length > 600;
  }
}

function showWorkbenchLink(item: ItemView, inWorkbench?: boolean): boolean {
  if (inWorkbench) return false;
  if (workbenchTab() === "tools" && selectedTool() === item.itemId) return false;
  return isLarge(item);
}

function WorkbenchLink(props: { itemId: string }) {
  return (
    <Pressable shape="inline" label={t("detail.openInWorkbench")} testID={`open-tool-${props.itemId}`} onPress={() => openToolInWorkbench(props.itemId)}>
      <Txt size="small" tone="3" hoverTone="1">
        {t("detail.openInWorkbench")}
      </Txt>
    </Pressable>
  );
}

function Header(props: { item: ItemView; inWorkbench?: boolean; note?: string; tone?: "2" | "3" | "4" | "destructive" }) {
  return (
    <If when={props.note || showWorkbenchLink(props.item, props.inWorkbench)}>
      <View class="flex-row items-center gap-2 pb-1">
        <If when={props.note}>
          {(note) => (
            <Txt size="small" tone={props.tone ?? "3"} lines={1} shrink>
              {note()}
            </Txt>
          )}
        </If>
        <View class="flex-1" />
        <If when={showWorkbenchLink(props.item, props.inWorkbench)}>
          <WorkbenchLink itemId={props.item.itemId} />
        </If>
      </View>
    </If>
  );
}

function TerminalView(props: { item: ItemView; inWorkbench?: boolean }) {
  const failed = () => props.item.exitCode != null && props.item.exitCode !== 0;
  const hasOutput = () => !!(props.item.outputHead || props.item.outputTail || props.item.omittedBytes);
  const showHeader = () => (props.inWorkbench && props.item.exitCode != null) || showWorkbenchLink(props.item, props.inWorkbench);
  return (
    <ToolDetail full={props.inWorkbench} follow={props.item.status === "running" ? props.item.outputHead + props.item.outputTail : undefined} testID="tool-terminal">
      <View class="w-full gap-1">
        <If when={showHeader()}>
          <View class="flex-row items-center gap-2">
            <If when={props.inWorkbench && props.item.exitCode != null}>
              <View class="flex-row items-center gap-2">
                <Icon name={failed() ? "x-circle" : "check-circle"} size={12} tone={failed() ? "destructive" : "success"} />
                <Txt size="small" tone={failed() ? "destructive" : "3"}>
                  {t("detail.exitCode", { code: props.item.exitCode ?? 0 })}
                </Txt>
              </View>
            </If>
            <View class="flex-1" />
            <If when={showWorkbenchLink(props.item, props.inWorkbench)}>
              <WorkbenchLink itemId={props.item.itemId} />
            </If>
          </View>
        </If>
        <If when={hasOutput()} else={<Txt size="small" tone="3">{t("detail.noOutput")}</Txt>}>
          <CommandOutput
            command={props.inWorkbench ? props.item.command : undefined}
            head={props.item.outputHead}
            tail={props.item.outputTail}
            omitted={props.item.omittedBytes}
          />
        </If>
      </View>
    </ToolDetail>
  );
}

function DiffView(props: { item: ItemView; inWorkbench?: boolean }) {
  const root = () => projectOf(currentThread())?.workspaceRoot;
  return (
    <ToolDetail full={props.inWorkbench} testID="tool-diff">
      <Header
        item={props.item}
        inWorkbench={props.inWorkbench}
        note={props.inWorkbench ? relativePath(props.item.newPath ?? props.item.path, root()) : undefined}
      />
      <DiffBlock hunks={props.item.hunks} />
    </ToolDetail>
  );
}

function SearchView(props: { item: ItemView; inWorkbench?: boolean }) {
  const root = () => projectOf(currentThread())?.workspaceRoot;
  const showLocations = () => props.item.locations.length > 0 && (props.item.action !== "read" || !props.item.preview);
  return (
    <ToolDetail full={props.inWorkbench} testID="tool-search">
      <View class="gap-1">
        <If when={showWorkbenchLink(props.item, props.inWorkbench)}>
          <View class="flex-row justify-end">
            <WorkbenchLink itemId={props.item.itemId} />
          </View>
        </If>
        <If when={showLocations()} else={<CodeText text={props.item.preview.replace(/\n$/, "")} />}>
          <Each of={props.item.locations} key="index">
            {(location) => {
              const path = () => relativePath(location().path, root());
              return (
                <CodeText text={location().line == null ? path() : t("detail.location", { path: path(), line: location().line })} />
              );
            }}
          </Each>
        </If>
      </View>
    </ToolDetail>
  );
}

function FetchView(props: { item: ItemView; inWorkbench?: boolean }) {
  const statusText = () => {
    const status = props.item.fetchStatus;
    if (status == null) return "";
    return props.item.fetchContentType
      ? t("detail.fetchStatus", { status, type: props.item.fetchContentType })
      : t("detail.fetchStatusCode", { status });
  };
  const statusTone = () => ((props.item.fetchStatus ?? 0) >= 400 ? "destructive" : "success");
  return (
    <ToolDetail full={props.inWorkbench} testID="tool-fetch">
      <View class="gap-1">
        <If when={props.item.fetchStatus != null || showWorkbenchLink(props.item, props.inWorkbench)}>
          <View class="flex-row items-center gap-2">
            <If when={props.item.fetchStatus != null}>
              <Txt size="small" tone={statusTone()}>
                {statusText()}
              </Txt>
            </If>
            <View class="flex-1" />
            <If when={showWorkbenchLink(props.item, props.inWorkbench)}>
              <WorkbenchLink itemId={props.item.itemId} />
            </If>
          </View>
        </If>
        <If when={props.item.preview.length > 0}>
          <Txt size="small" tone="2">
            {props.item.preview}
          </Txt>
        </If>
      </View>
    </ToolDetail>
  );
}

export function PlanEntries(props: { entries: PlanEntryView[] }) {
  return (
    <View class="gap-1">
      <Each of={props.entries} key="index">
        {(entry) => (
          <View class="flex-row items-center gap-2">
            <Icon
              name={entry().status === "completed" ? "check-circle" : entry().status === "inProgress" ? "loader" : "dashed-circle"}
              size={14}
              tone={entry().status === "pending" ? "4" : "2"}
            />
            <Txt size="step" tone={entry().status === "inProgress" ? "1" : "3"}>
              {entry().content}
            </Txt>
          </View>
        )}
      </Each>
    </View>
  );
}

function PlanView(props: { item: ItemView; inWorkbench?: boolean }) {
  return (
    <ToolDetail full={props.inWorkbench} testID="tool-plan">
      <PlanEntries entries={props.item.entries} />
    </ToolDetail>
  );
}

function ImageResult(props: { item: ItemView; inWorkbench?: boolean }) {
  return (
    <ToolDetail full={props.inWorkbench} testID="tool-image">
      <View class="gap-2">
        <Each of={props.item.images} key="index">
          {(image) => <Image src={image().src} class="max-h-[240px] w-full rounded-md" style={{ objectFit: "contain" }} />}
        </Each>
        <Txt size="small" tone="4">
          {props.item.images[0]?.mimeType ?? t("detail.image")}
        </Txt>
      </View>
    </ToolDetail>
  );
}

function StructuredView(props: { item: ItemView; inWorkbench?: boolean }) {
  return (
    <ToolDetail full={props.inWorkbench} testID="tool-structured">
      <View class="gap-1.5">
        <Header item={props.item} inWorkbench={props.inWorkbench} note={props.inWorkbench ? props.item.tool : undefined} />
        <CodeText text={props.item.preview.replace(/\n$/, "")} />
      </View>
    </ToolDetail>
  );
}

function DelegationView(props: { item: ItemView; inWorkbench?: boolean }) {
  const child = () => (props.item.childThreadId ? threads().find((candidate) => candidate.threadId === props.item.childThreadId) : undefined);
  const pinned = () => {
    const found = child();
    return found ? pinnedChild()?.threadId === found.threadId : false;
  };
  return (
    <ToolDetail full={props.inWorkbench} testID="tool-delegation">
      <View class="gap-1.5">
        <Txt size="small" tone="3">
          {props.item.conclusion ?? props.item.target}
        </Txt>
        <If when={child()}>
          {(found) => (
            <View class="flex-row items-center gap-3">
              <Pressable
                shape="inline"
                label={t("subagents.open")}
                testID={`delegation-open-${props.item.itemId}`}
                onPress={() => openThread(found().threadId, found().envId)}
              >
                <Txt size="small" tone="3" hoverTone="1">
                  {t("subagents.open")}
                </Txt>
              </Pressable>
              <Pressable
                shape="inline"
                label={pinned() ? t("subagents.unpin") : t("subagents.pin")}
                testID={`delegation-pin-${props.item.itemId}`}
                onPress={() => (pinned() ? unpinChild() : pinChild(found()))}
              >
                <Txt size="small" tone="3" hoverTone="1">
                  {pinned() ? t("subagents.unpin") : t("subagents.pin")}
                </Txt>
              </Pressable>
            </View>
          )}
        </If>
      </View>
    </ToolDetail>
  );
}

export function ToolView(props: { item: ItemView; inWorkbench?: boolean }) {
  const kind = () => toolKind(props.item);
  return (
    <>
      <If when={kind() === "terminal"}>
        <TerminalView item={props.item} inWorkbench={props.inWorkbench} />
      </If>
      <If when={kind() === "diff"}>
        <DiffView item={props.item} inWorkbench={props.inWorkbench} />
      </If>
      <If when={kind() === "search"}>
        <SearchView item={props.item} inWorkbench={props.inWorkbench} />
      </If>
      <If when={kind() === "fetch"}>
        <FetchView item={props.item} inWorkbench={props.inWorkbench} />
      </If>
      <If when={kind() === "plan"}>
        <PlanView item={props.item} inWorkbench={props.inWorkbench} />
      </If>
      <If when={kind() === "image"}>
        <ImageResult item={props.item} inWorkbench={props.inWorkbench} />
      </If>
      <If when={kind() === "delegation"}>
        <DelegationView item={props.item} inWorkbench={props.inWorkbench} />
      </If>
      <If when={kind() === "structured"}>
        <StructuredView item={props.item} inWorkbench={props.inWorkbench} />
      </If>
    </>
  );
}
