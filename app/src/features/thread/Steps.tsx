import { Button } from "../../ui/Button";
import { corner } from "../../ui/control";
import { ImagePreview, LargeImage } from "../../ui/ImagePreview";
import { ResultContext, type ReaderPage } from "../../ui/Result";
import { computed, Image, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, formatElapsed, joinParts, tn } from "../../i18n/format";
import { pending } from "../../lib/timers";
import { failureText } from "../../shared/failures";
import { titleFrom } from "../../store/threads";
import { MessageAttachments } from "../composer/Attachments";
import { AgentLogo } from "../../ui/AgentLogo";
import { modelName } from "../../store/models";
import { agentOf, approvals, approvalsFor, rootOf } from "../../store/session";
import { chatImage, type ImageTarget } from "../../store/images";
import type { ContextResetReason, ItemView, ModelSelectionView, PlanEntryStatus } from "../../store/types";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { isExpanded, toggleExpanded } from "./expanded";
import { downloadFile, openFile, type WorkspaceSubject } from "./openFile";
import { downloads, FileMenu } from "../workbench/FileItems";
import { CodeBlock } from "../../ui/CodeBlock";
import { Skeleton, SkeletonBar } from "../../ui/Skeleton";
import { Markdown } from "../../ui/Markdown";
import { answerSummary } from "../composer/questions";
import { isRunning, isSilent, shownOutput, type VisibleOutput } from "./commandOutput";
import { describeItem, exploredSummary, workedSummary, type StepText } from "./describe";
import { DelegatedResults } from "./DelegatedResults";
import { FoundTools, ToolInput, ToolOutput } from "./ToolCall";
import { CodeText, CommandOutput, DetailFrame, FileHeader, languageOf, ShellCommand, ToolDetail, ToolResult } from "./ToolDetail";
import { DiffBlock, diffText } from "./DiffBlock";
import { imagePlace, threadImageResolver } from "./images";
import { relativePath } from "./paths";
import { hasImage, itemKey, isProviderFailure } from "./rows";
import { browserSettings } from "../workbench/browser/state";
import { isCompactCommand } from "../workbench/compact";
import { WebLink, WebLinks, outputLinks, webLinks } from "./WebLinks";
import { externalWebLink, openLink } from "./open";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { ObjectRow } from "./ObjectRow";
import { StepLine } from "./StepLine";
import { showsInput } from "./toolText";

const planIcons: Record<PlanEntryStatus, IconName> = {
  completed: "check-circle",
  inProgress: "loader",
  pending: "pending",
};

function approvalFor(value: ItemView) {
  return approvals().find((approval) => approval.itemId === value.itemId);
}

const planStatus: Record<PlanEntryStatus, () => string> = {
  completed: () => t("step.taskDone"),
  inProgress: () => t("step.taskActive"),
  pending: () => t("step.taskPending"),
};

export function PlanList(props: { value: ItemView; table?: boolean }) {
  return (
    <View classList={{ "gap-1": !props.table }}>
      <Each of={props.value.entries} key="index">
        {(entry, index) => (
          <View
            class="flex-row items-start gap-2"
            classList={{ "px-3 py-1.5": props.table === true, "border-t border-line-1": props.table === true && index() > 0 }}
          >
            <View class="h-5.5 w-4 shrink-0 items-center justify-center">
              <Icon
                name={planIcons[entry().status]}
                size={14}
                tone={entry().status === "pending" ? "4" : "2"}
              />
            </View>
            <View class="min-w-0 flex-1">
              <Txt size="step" tone={entry().status === "inProgress" ? "1" : "3"}>
                {entry().content}
              </Txt>
            </View>
            <If when={props.table}>
              <Txt size="step" tone="4" lines={1}>{planStatus[entry().status]()}</Txt>
            </If>
          </View>
        )}
      </Each>
    </View>
  );
}

function FileRead(props: { value: ItemView }) {
  const scope = ThreadScopeContext();
  const path = () => relativePath(props.value.target, rootOf(scope.thread()));
  const line = () => props.value.locations[0]?.line ?? undefined;
  return (
    <ToolResult testID="tool-read" title={path()} format="code" text={() => props.value.preview}>
      {() => (
        <DetailFrame testID="tool-file-read">
          <FileHeader
            path={path()}
            label={path()}
            canOpen={!path().startsWith("/")}
            line={line()}
          />
          <CodeBlock framed code={props.value.preview.replace(/\n$/, "")} language={languageOf(props.value.target)} />
        </DetailFrame>
      )}
    </ToolResult>
  );
}

function ReadResult(props: { value: ItemView }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const root = computed(() => rootOf(scope.thread()));
  const read = () => props.value.action === "read" && props.value.preview.length > 0;
  const showLocations = () => props.value.locations.length > 0 && !read();
  const locationLabel = (path: string, line: number | null | undefined) =>
    line == null ? path : t("detail.location", { path, line });
  const locations = () => props.value.locations.map(loc => locationLabel(relativePath(loc.path, root()), loc.line)).join("\n");
  return (
    <If when={showLocations()} else={
      <If when={read()} else={
        <DetailFrame padded>
          <ToolResult testID="tool-list" title={props.value.target} format="text" text={() => props.value.preview}>
            {() => <CodeText text={props.value.preview.replace(/\n$/, "")} />}
          </ToolResult>
        </DetailFrame>
      }><FileRead value={props.value} /></If>
    }>
      <DetailFrame padded>
        <ToolResult testID="tool-locations" title={props.value.target} format="text" text={locations}>
          {() => (
            <VirtualRows each={props.value.locations} keyExtractor="index" estimatedItemSize={19} contentClass="gap-2">
              {(location) => {
                const path = () => relativePath(location().path, root());
                const label = () => locationLabel(path(), location().line);
                const canOpen = () => !path().startsWith("/");
                const subject = (): WorkspaceSubject => ({
                  kind: "workspace", envId: scope.envId() ?? "", threadId: scope.threadId(), path: path(), line: location().line ?? undefined,
                });
                const open = () => openFile({ host, testID: "tool-location", subject: subject() });
                return (
                  <If when={canOpen()} else={<CodeText text={label()} />}>
                    <FileMenu subject={subject()} open={open} trigger={
                      <Pressable shape="reference" label={label()} onPress={open}>
                        <Txt size="code" tone="reference">
                          {label()}
                        </Txt>
                      </Pressable>
                    } />
                  </If>
                );
              }}
            </VirtualRows>
          )}
        </ToolResult>
      </DetailFrame>
    </If>
  );
}

type ImageSource = { itemId: string } | { itemId: string; index: number; updatedAt: number };
type ImageEntry = { key: string; label: string; description?: string; path?: string; source: ImageSource };

const THUMB_HEIGHT = 112;

function imageTarget(source: ImageSource, envId: string | null, threadId: string | null): ImageTarget | null {
  if (!threadId || !envId) return null;
  return "index" in source ? { kind: "tool", envId, threadId, ...source } : { kind: "viewed", envId, threadId, itemId: source.itemId };
}

function imageEntries(items: ItemView[]): ImageEntry[] {
  return items.flatMap(({ itemId, updatedAt, images, viewedImage }) => [
    ...(viewedImage ? [{ key: `${itemId}:viewed`, label: viewedImage, path: viewedImage, source: { itemId } }] : []),
    ...images.map((image, index) => ({
      key: `${itemId}:${index}`,
      label: t("detail.toolOutputImageNumber", { index: index + 1 }),
      description: image.mimeType,
      source: { itemId, index, updatedAt },
    })),
  ]);
}

function GalleryImage(props: { target: ImageTarget | null; name: string; area?: { width: number; height: number } }) {
  const { src } = chatImage(() => props.target);
  return (
    <If when={props.area} else={
      <If when={src()} else={<View class="h-full w-full bg-surface-1" />}>
        {(url) => <Image src={url()} role="image" accessibilityLabel={props.name} class="h-full w-full object-cover" />}
      </If>
    }>
      {(area) => <LargeImage src={src()} name={props.name} area={area()} />}
    </If>
  );
}

function turnGallery(scope: ReturnType<typeof ThreadScopeContext>, turnId: string | undefined): ReaderPage[] {
  if (!turnId) return [];
  const envId = scope.envId();
  const threadId = scope.threadId();
  const { ids, item: layout } = scope.rowItems();
  const items = ids.flatMap((id) => {
    const value = layout(id);
    const full = value && value.turnId === turnId && hasImage(value) ? scope.item(id) : undefined;
    return full ? [full] : [];
  });
  return imageEntries(items).map((entry) => {
    const target = imageTarget(entry.source, envId, threadId);
    return {
      key: entry.key,
      title: entry.label,
      render: (area) => <GalleryImage target={target} name={entry.label} area={area()} />,
      thumb: () => <GalleryImage target={target} name={entry.label} />,
    };
  });
}

function OutputImage(props: { entry: ImageEntry; testID: string; thumbnail?: boolean; gallery?: () => { start: number; list: ReaderPage[] } | undefined }) {
  const scope = ThreadScopeContext();
  const { src } = chatImage(() => imageTarget(props.entry.source, scope.envId(), scope.threadId()));
  const ratio = signal(4 / 3);
  const file = () => {
    const [path, envId] = [props.entry.path, scope.envId()];
    return path && envId ? { kind: "workspace" as const, envId, threadId: scope.threadId(), path: relativePath(path, rootOf(scope.thread())) } : undefined;
  };
  const place = () => {
    const subject = file();
    return subject && { ...imagePlace(subject), download: downloads(subject) ? () => void downloadFile(subject) : undefined };
  };
  return (
    <View
      class="min-w-0 justify-center"
      classList={{ [`shrink-0 shadow-md ${corner.box}`]: props.thumbnail === true, "h-64 w-full": !props.thumbnail }}
      style={props.thumbnail ? { height: THUMB_HEIGHT, width: Math.round(THUMB_HEIGHT * ratio()) } : undefined}
    >
      <ImagePreview src={src()} name={props.entry.label} testID={scopedTestId(scope, props.testID)} fill gallery={props.gallery} {...place()}>
        {(image) => (
          <Image
            testID={scopedTestId(scope, props.testID)}
            src={image()}
            role="image"
            accessibilityLabel={props.entry.label}
            accessibilityDescription={props.entry.description}
            onLoad={({ size }) => { if (size.width > 0 && size.height > 0) ratio.set(Math.min(3, Math.max(0.5, size.width / size.height))); }}
            class={`h-full w-full ${corner.box}`}
            classList={{ "object-cover": props.thumbnail === true, "object-contain": !props.thumbnail }}
          />
        )}
      </ImagePreview>
    </View>
  );
}

function ViewedImage(props: { itemId: string; path: string }) {
  return <OutputImage entry={{ key: `${props.itemId}:viewed`, label: props.path, path: props.path, source: { itemId: props.itemId } }} testID="viewed-image" />;
}

function ImageStrip(props: { entries: ImageEntry[]; testID: string; gallery: () => ReaderPage[] }) {
  const open = (key: string) => () => {
    const list = props.gallery();
    const start = list.findIndex((page) => page.key === key);
    return start < 0 ? undefined : { start, list };
  };
  return (
    <Scroll horizontal class="mt-1 w-full" contentClass="flex-row gap-2 px-1 pb-2 pt-0.5" scrollbar={false}>
      <Each of={props.entries} key={(entry) => entry.key}>
        {(entry) => <OutputImage entry={entry()} testID={props.testID} thumbnail gallery={open(entry().key)} />}
      </Each>
    </Scroll>
  );
}

function FoldedImages(props: { items: ItemView[]; rowKey: string }) {
  const scope = ThreadScopeContext();
  const viewed = computed(() => imageEntries(props.items.map((item) => ({ ...item, images: [] }))));
  const outputs = computed(() => imageEntries(props.items.map((item) => ({ ...item, viewedImage: undefined }))));
  const gallery = () => turnGallery(scope, props.items[0]?.turnId);
  const key = () => `images:${props.rowKey}`;
  const open = () => isExpanded(scope.threadId(), key());
  return (
    <>
      <If when={viewed().length > 0}>
        <ImageStrip entries={viewed()} testID="viewed-image-thumbnail" gallery={gallery} />
      </If>
      <If when={outputs().length > 0}>
        <StepLine
          testID={scopedTestId(scope, "tool-images-toggle")}
          text={{ verb: tn("detail.toolImages", outputs().length), live: false, expandable: true }}
          open={open()}
          onToggle={() => toggleExpanded(scope.threadId(), key())}
        />
        <If when={open()}>
          <ImageStrip entries={outputs()} testID="tool-image-thumbnail" gallery={gallery} />
        </If>
      </If>
    </>
  );
}

function SearchResults(props: { value: ItemView }) {
  const scope = ThreadScopeContext();
  return (
    <View class="gap-2" testID="tool-web-results">
      <Each of={props.value.webResults} key="index">
        {(result) => {
          const label = () => result().title ?? result().url ?? t("detail.searchResult");
          return (
            <View class="items-start gap-0.5">
              <If when={externalWebLink(result().url)} else={<Txt size="step" tone="2">{label()}</Txt>}>
                {(url) => (
                  <>
                    <If when={scope.selection()} else={<Txt size="step" tone="2">{label()}</Txt>}>
                      {(ref) => <WebLink thread={ref()} url={url()} title={label()} />}
                    </If>
                    <If when={!!result().title && label() !== url()}>
                      <View class="min-w-0 self-stretch" selectable>
                        <Txt size="small" tone="3">{url()}</Txt>
                      </View>
                    </If>
                  </>
                )}
              </If>
              <If when={result().snippet}>{(snippet) => <Txt size="small" tone="4">{snippet()}</Txt>}</If>
            </View>
          );
        }}
      </Each>
    </View>
  );
}

function GenericDetail(props: { value: ItemView }) {
  const scope = ThreadScopeContext();
  return (
    <View class="gap-2">
      <If when={props.value.foundTools}>{(tools) => <FoundTools tools={tools()} />}</If>
      <If when={showsInput(props.value, undefined)}><ToolInput fields={props.value.input} /></If>
      <If when={props.value.browserUnavailable ? scope.selection() : null}>
        {(thread) => <View class="items-start gap-1">
          <Txt size="small" tone="3">{t("browser.unavailable")}</Txt>
          <Button label={t("browser.settings")} size="small" icon="settings" variant="outline" onPress={() => browserSettings(thread().envId)} />
        </View>}
      </If>
      <If when={props.value.images.length > 0}>
        <View class="gap-1.5" testID="tool-image">
          <Each of={props.value.images} key="index">
            {(image, index) => (
              <OutputImage
                entry={{
                  key: `${props.value.itemId}:${index()}`,
                  source: { itemId: props.value.itemId, index: index(), updatedAt: props.value.updatedAt },
                  label: props.value.images.length === 1 ? t("detail.toolOutputImage") : t("detail.toolOutputImageNumber", { index: index() + 1 }),
                  description: image().mimeType,
                }}
                testID="tool-output-image"
              />
            )}
          </Each>
          <Txt size="small" tone="4">
            {props.value.images[0]?.mimeType ?? t("detail.image")}
          </Txt>
        </View>
      </If>
      <If when={props.value.webResults.length > 0}>
        <ToolResult testID="tool-sources" title={t("result.search")} format="text"
          text={() => props.value.webResults.map(r => [r.title, r.url, r.snippet].filter(Boolean).join("\n")).join("\n\n")}>
          {() => <SearchResults value={props.value} />}
        </ToolResult>
      </If>
      <If when={props.value.pushHookApprovalUnavailable} else={
        <If when={props.value.parts.length > 0}><ToolOutput value={props.value} /></If>
      }>
        <Txt size="step" tone="destructive">{t("detail.pushHookApprovalUnavailable")}</Txt>
      </If>
    </View>
  );
}

function EditResult(props: { value: ItemView }) {
  const scope = ThreadScopeContext();
  const path = () => relativePath(props.value.newPath ?? props.value.path, rootOf(scope.thread()));
  return (
    <ToolResult testID="tool-diff" title={path()} format="diff" text={() => diffText(props.value.hunks)}>
      {() => (
        <DetailFrame testID="tool-file-edit">
          <FileHeader path={path()} label={path()} canOpen={!path().startsWith("/") && props.value.action !== "delete"} line={props.value.hunks[0]?.newStart} />
          <View class="py-1">
            <DiffBlock hunks={props.value.hunks} />
          </View>
        </DetailFrame>
      )}
    </ToolResult>
  );
}

function CommandTail(props: { value: ItemView; output: VisibleOutput }) {
  const scope = ThreadScopeContext();
  const links = computed(() => outputLinks(`${props.output.head}\n${props.output.tail}`));
  return (
    <If when={!props.output.waiting} else={
      <Skeleton class="h-5 justify-center" testID="command-output-loading"><SkeletonBar class="h-2 w-40" fill="soft" /></Skeleton>
    }>
      <If when={isSilent(props.output)} else={<CommandOutput head={props.output.head} tail={props.output.tail} omitted={props.output.omitted} partial={props.output.partial} />}>
        <If when={!isRunning(props.value) && !props.output.error && !props.output.partial}>
          <Txt size="code" tone="4" italic>{t("detail.noOutput")}</Txt>
        </If>
      </If>
      <If when={scope.selection()}>{(ref) => <WebLinks prefix="command-output" thread={ref()} urls={links()} />}</If>
      <If when={props.output.error}>{(error) => <Txt size="small" tone="warning">{failureText(error())}</Txt>}</If>
    </If>
  );
}

function CommandResult(props: { value: ItemView; output: VisibleOutput; command: boolean }) {
  const tail = () => <CommandTail value={props.value} output={props.output} />;
  return (
    <If when={props.command} else={tail()}>
      <DetailFrame padded>
        <ShellCommand command={props.value.command} />
        {tail()}
      </DetailFrame>
    </If>
  );
}

export function StepDetail(props: { value: ItemView; withCommand?: boolean }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const kind = () => props.value.kind;
  const output = shownOutput(() => props.value);
  const followed = computed<string | null>((id: string | null | undefined) => {
    const { itemId, status } = props.value;
    return kind() === "execCommand" && (status === "running" || status === "failed" || id === itemId) ? itemId : null;
  });
  return (
    <ToolDetail media={!!props.value.viewedImage || props.value.images.length > 0} follow={followed() !== null}>
      <If when={kind() === "userMsg"}><DelegatedResults value={props.value} /></If>
      <If when={kind() === "system"}>
        <Txt size="step" tone="2">{props.value.systemDetail}</Txt>
      </If>
      <If when={kind() === "thought"}>
        <Markdown text={props.value.text} size="small" hostLinks={webLinks(scope.selection(), "small")}
          onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread(), host)} resolveImage={threadImageResolver(scope.envId(), scope.threadId())} />
      </If>
      <If when={kind() === "plan"}><DetailFrame testID="tool-tasks"><PlanList value={props.value} table /></DetailFrame></If>
      <If when={props.value.viewedImage}>{(path) => <ViewedImage itemId={props.value.itemId} path={path()} />}</If>
      <If when={kind() === "readSearch" && (props.value.preview || props.value.locations.length > 0)}>
        <ReadResult value={props.value} />
      </If>
      <If when={kind() === "generic"}><GenericDetail value={props.value} /></If>
      <If when={kind() === "editDiff"}><EditResult value={props.value} /></If>
      <If when={kind() === "execCommand"}><CommandResult value={props.value} output={output()} command={props.withCommand !== false} /></If>
      <If when={kind() === "question"}><Txt size="small" tone="3">{answerSummary(props.value)}</Txt></If>
    </ToolDetail>
  );
}

function TasksRow(props: { text: StepText; testID: string; open: boolean; onToggle?: () => void }) {
  return (
    <ObjectRow
      testID={props.testID}
      mark={<Icon name="plan" size={16} tone="3" />}
      title={props.text.verb}
      tone="3"
      note={props.text.object}
      label={joinParts([props.text.verb, props.text.object].filter((part): part is string => !!part))}
      open={props.onToggle ? props.open : undefined}
      onPress={props.onToggle}
    />
  );
}

function stepFile(item: ItemView, scope: ReturnType<typeof ThreadScopeContext>): WorkspaceSubject | undefined {
  const named = item.kind === "editDiff" && item.action !== "delete" ? item.newPath ?? item.path : undefined;
  const path = item.kind === "readSearch" && item.action === "read" ? item.target : named;
  return path ? { kind: "workspace", envId: scope.envId() ?? "", threadId: scope.threadId(), path: relativePath(path, rootOf(scope.thread())) } : undefined;
}

export function ItemStep(props: { itemId: string; tail: boolean; names?: ReadonlyMap<string, string> }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const value = () => scope.item(props.itemId);
  return (
    <If when={value()}>
      {(current) => {
        const approval = () => approvalFor(current());
        const key = () => itemKey(props.itemId);
        const open = () => isProviderFailure(current()) !== isExpanded(scope.threadId(), key());
        const text = computed(() => describeItem(current(), approval(), open(), props.tail, { root: rootOf(scope.thread()), names: props.names }));
        const shown = () => open() && text().expandable;
        const testID = () => scopedTestId(scope, `step-${props.itemId}`);
        const toggle = () => text().expandable ? () => toggleExpanded(scope.threadId(), key()) : undefined;
        const line = () => <StepLine testID={testID()} text={text()} active={props.tail} open={shown()} onToggle={toggle()} />;
        const file = computed(() => stepFile(current(), scope));
        return (
          <View class="w-full">
            <If when={current().kind === "plan" && !text().waiting} else={
              <If when={file()} else={line()}>
                {(subject) => <FileMenu subject={subject()} trigger={line()} open={() => openFile({ host, testID: "step-file", subject: subject() })} />}
              </If>
            }>
              <TasksRow testID={testID()} text={text()} open={shown()} onToggle={toggle()} />
            </If>
            <If when={!shown() && (current().viewedImage || current().images.length > 0)}>
              <FoldedImages items={[current()]} rowKey={key()} />
            </If>
            <If when={shown()}><StepDetail value={current()} /></If>
          </View>
        );
      }}
    </If>
  );
}

function stepItems(ids: string[], item: (id: string) => ItemView | undefined) {
  return ids.map(item).filter((value): value is ItemView => value !== undefined);
}

export function ExploredStep(props: { rowKey: string; itemIds: string[]; open: boolean; tail: boolean }) {
  const scope = ThreadScopeContext();
  const values = computed(() => {
    const lookup = scope.rowItems().item;
    return props.itemIds.flatMap(id => lookup(id) ?? []);
  });
  const media = computed(() => stepItems(values().filter(hasImage).map(item => item.itemId), scope.item));
  const approval = () => approvals().find((entry) => entry.itemId != null && props.itemIds.includes(entry.itemId));
  const text = computed(() => exploredSummary(values(), item => scope.item(item.itemId), approval(), props.tail, props.open, rootOf(scope.thread())));
  return (
    <View>
      <StepLine
        testID={scopedTestId(scope, "trace-segment")}
        text={text()}
        active={props.tail}
        open={props.open}
        onToggle={() => toggleExpanded(scope.threadId(), props.rowKey)}
      />
      <If when={!props.open}><FoldedImages items={media()} rowKey={props.rowKey} /></If>
    </View>
  );
}

export function MediaStep(props: { rowKey: string; itemIds: string[] }) {
  const scope = ThreadScopeContext();
  return <FoldedImages items={stepItems(props.itemIds, scope.item)} rowKey={props.rowKey} />;
}

export function WorkedStep(props: { rowKey: string; durationMs: number; stopped: boolean; open: boolean; itemIds: string[] }) {
  const scope = ThreadScopeContext();
  const root = computed(() => rootOf(scope.thread()));
  const summary = computed(() => {
    if (props.open) return undefined;
    const lookup = scope.rowItems().item;
    return workedSummary(props.itemIds.flatMap(id => lookup(id) ?? []), root());
  });
  return (
    <StepLine
      testID={scopedTestId(scope, "worked")}
      text={{ verb: props.stopped ? t("step.stopped") : t("step.worked"), object: formatDuration(props.durationMs), summary: summary(), live: false, expandable: props.itemIds.length > 0 }}
      open={props.open}
      onToggle={props.itemIds.length ? () => toggleExpanded(scope.threadId(), props.rowKey) : undefined}
    />
  );
}

export function ThinkingStep(props: { compacting: boolean }) {
  const scope = ThreadScopeContext();
  return (
    <StepLine testID={scopedTestId(scope, props.compacting ? "compacting" : "thinking")} active
      text={{ verb: props.compacting ? t("step.compacting") : t("step.thinking"), live: true, expandable: false }} />
  );
}

export function WorkingStep(props: { startedAt: number }) {
  const scope = ThreadScopeContext();
  const now = signal(Date.now());
  pending().every(1000, () => now.set(Date.now()));
  const waiting = () => approvalsFor(scope.threadId(), scope.envId()).length > 0;
  return (
    <View testID={scopedTestId(scope, "working")} class="flex-row items-center gap-1 self-start py-px">
      <Txt size="step" tone={waiting() ? "warning" : "3"} lines={1}>
        {waiting() ? t("step.awaitingApproval") : t("step.working")}
      </Txt>
      <Txt size="step" tone="4" tabular>
        {formatElapsed(now() - props.startedAt)}
      </Txt>
    </View>
  );
}

const resetTexts: Record<ContextResetReason, () => string> = {
  userRequested: () => t("thread.newContext"),
  resumeFailed: () => t("thread.newContextResumeFailed"),
};

function HandoffDetails(props: { itemId: string; sameAgent: boolean }) {
  const scope = ThreadScopeContext();
  const summary = computed(() => {
    const { ids, item: lookup } = scope.rowItems();
    const paths = new Set<string>();
    let request: ItemView | undefined;
    for (let index = ids.indexOf(props.itemId) - 1; index >= 0; index--) {
      const id = ids[index];
      const item = id && lookup(id);
      if (!item || (item.kind === "contextReset" && !scope.item(item.itemId)?.handoffFrom)) break;
      if (item.kind === "editDiff" && paths.size < 3) paths.add(relativePath(item.newPath ?? item.path, rootOf(scope.thread())));
      if (item.kind === "userMsg" && !item.wake && !item.movedFrom && !isCompactCommand(item.text)) {
        request = scope.item(item.itemId);
        break;
      }
    }
    return {
      text: titleFrom(request?.text ?? "", scope.envId() ?? ""),
      files: [...paths].reverse(),
      attachments: request?.attachments.slice(0, 3) ?? [],
    };
  });
  return (
    <View class="max-w-full flex-row items-center gap-3 self-center pt-2" testID={scopedTestId(scope, "handoff-details")}>
      <If when={summary().attachments.length > 0}>
        <View class="max-w-28">
          <MessageAttachments envId={scope.envId() ?? ""} threadId={scope.threadId() ?? ""} attachments={summary().attachments}
            testID={scopedTestId(scope, "handoff-attachments")} />
        </View>
      </If>
      <View class="min-w-0 shrink gap-1">
        <Each of={summary().files}>
          {(path) => (
            <View class="flex-row items-center gap-1">
              <Icon name="file" size={14} tone="3" />
              <Txt size="small" tone="3" lines={1} shrink>{path()}</Txt>
            </View>
          )}
        </Each>
        <Txt size="small" tone="3" lines={2}>{summary().text || (props.sameAgent ? t("thread.continued") : t("thread.recentContext"))}</Txt>
      </View>
    </View>
  );
}

export function ContextRule(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  const reason = () => value()?.resetReason ?? "userRequested";
  const key = () => `rule:${props.itemId}`;
  const open = () => isExpanded(scope.threadId(), key());
  const handoff = computed(() => {
    const from = value()?.handoffFrom;
    const to = value()?.handoffTo;
    if (!from || !to) return undefined;
    const model = (choice: ModelSelectionView) => {
      const agent = agentOf(choice.agentId, scope.envId() ?? "");
      return { agent, name: modelName(agent, choice.modelId) || agent?.name || choice.agentId };
    };
    const before = model(from), after = model(to);
    return { models: [before, after], label: t("thread.modelHandoff", { from: before.name, to: after.name }) };
  });
  return (
    <View class="w-full">
      <View class="flex-row items-center gap-3">
        <View class="h-px flex-1 bg-line-1" />
        <If when={handoff()} else={<Txt size="small" tone="4">{value()?.kind === "generic" ? t("step.compacted") : resetTexts[reason()]()}</Txt>}>
          {(pair) => (
            <Pressable shape="link" expanded={open()} testID={scopedTestId(scope, "model-handoff")}
              label={pair().label}
              onPress={() => toggleExpanded(scope.threadId(), key())}>
              <View class="min-w-0 shrink flex-row items-center gap-2 py-1">
                <Each of={pair().models} key="index">
                  {(model, index) => (
                    <>
                      <If when={index() > 0}><Icon name="arrow-right" size={14} tone="3" /></If>
                      <View class="min-w-0 shrink flex-row items-center gap-1.5">
                        <If when={model().agent}>{(agent) => <AgentLogo kind={agent().kind} size={14} />}</If>
                        <Txt size="small" tone="3" lines={1} shrink>{model().name}</Txt>
                      </View>
                    </>
                  )}
                </Each>
              </View>
            </Pressable>
          )}
        </If>
        <View class="h-px flex-1 bg-line-1" />
      </View>
      <If when={handoff() && open()}>
        <HandoffDetails itemId={props.itemId} sameAgent={value()?.handoffFrom?.agentId === value()?.handoffTo?.agentId} />
      </If>
    </View>
  );
}
