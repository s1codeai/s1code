import { ImagePreview } from "../../ui/ImagePreview";
import { computed, Image, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, formatElapsed, tn } from "../../i18n/format";
import { pending } from "../../lib/timers";
import { failureText } from "../../shared/failures";
import { approvals, approvalsFor, rootOf } from "../../store/session";
import { chatImage } from "../../store/images";
import type { CommandOutputView, ContextResetReason, ItemKind, ItemView, PlanEntryStatus } from "../../store/types";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { isExpanded, toggleExpanded } from "./expanded";
import { openFileInWorkbench } from "../../shared/panes";
import { CodeBlock } from "../../ui/CodeBlock";
import { Markdown } from "../../ui/Markdown";
import { answerSummary } from "../composer/questions";
import { isRunning, isSilent, shownOutput } from "./commandOutput";
import { activeItem, describeItem, exploredSummary } from "./describe";
import { CodeText, CommandOutput, FileFrame, FileHeader, languageOf, ShellCommand, StructuredOutput, ToolDetail } from "./ToolDetail";
import { DiffBlock } from "./DiffBlock";
import { threadImageResolver } from "./images";
import { relativePath } from "./paths";
import { itemKey, isProviderFailure } from "./rows";
import { externalWebLink, openLink } from "./open";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { StepLine } from "./StepLine";

function readIcon(value: ItemView): IconName {
  if (value.action === "search") return "search";
  return value.action === "list" ? "folder" : "file";
}

function toolIcon(value: ItemView): IconName {
  if (value.action === "search") return value.webSearch ? "web" : "search";
  if (value.action === "fetch") return "cloud";
  return value.action === "read" ? "file" : "tool";
}

const stepIcons: Record<ItemKind, (value: ItemView) => IconName> = {
  execCommand: () => "terminal",
  editDiff: () => "diff",
  readSearch: readIcon,
  plan: () => "plan",
  thought: () => "chat",
  question: () => "chat",
  userMsg: () => "chat",
  system: () => "alert-circle",
  secretRequest: () => "shield",
  htmlRender: () => "web",
  agentMsg: toolIcon,
  sentMessage: toolIcon,
  proposedPlan: toolIcon,
  contextReset: toolIcon,
  delegation: toolIcon,
  generic: toolIcon,
};

const planIcons: Record<PlanEntryStatus, IconName> = {
  completed: "check-circle",
  inProgress: "loader",
  pending: "pending",
};

function approvalFor(value: ItemView) {
  return approvals().find((approval) => approval.itemId === value.itemId);
}

export function PlanList(props: { value: ItemView }) {
  return (
    <View class="gap-1">
      <Each of={props.value.entries} key="index">
        {(entry) => (
          <View class="flex-row items-center gap-2">
            <Icon
              name={planIcons[entry().status]}
              size={14}
              tone={entry().status === "pending" ? "4" : "2"}
            />
            <Txt size="step" tone={entry().status === "inProgress" ? "1" : "3"} shrink>
              {entry().content}
            </Txt>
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
    <FileFrame testID="tool-file-read">
      <FileHeader
        path={path()}
        label={path()}
        canOpen={!path().startsWith("/")}
        line={line()}
        trailer={props.value.lines != null ? tn("step.lines", props.value.lines) : undefined}
      />
      <CodeBlock framed code={props.value.preview.replace(/\n$/, "")} language={languageOf(props.value.target)} />
    </FileFrame>
  );
}

function ReadResult(props: { value: ItemView }) {
  const scope = ThreadScopeContext();
  const root = computed(() => rootOf(scope.thread()));
  const read = () => props.value.action === "read" && props.value.preview.length > 0;
  const showLocations = () => props.value.locations.length > 0 && !read();
  return (
    <If when={showLocations()} else={<If when={read()} else={<CodeText text={props.value.preview.replace(/\n$/, "")} />}><FileRead value={props.value} /></If>}>
      <VirtualRows each={props.value.locations} keyExtractor="index" estimatedItemSize={19} contentClass="gap-2">
        {(location) => {
          const path = () => relativePath(location().path, root());
          const label = () => {
            const line = location().line;
            return line == null ? path() : t("detail.location", { path: path(), line });
          };
          const canOpen = () => !path().startsWith("/");
          return (
            <If when={canOpen()} else={<CodeText text={label()} />}>
              <Pressable
                shape="inline"
                label={label()}
                onPress={() => openFileInWorkbench(path(), location().line ?? undefined)}
              >
                <Txt size="code" tone="2" hoverTone="1">
                  {label()}
                </Txt>
              </Pressable>
            </If>
          );
        }}
      </VirtualRows>
    </If>
  );
}

type ImageSource = { path: string } | { itemId: string; index: number; updatedAt: number };

function OutputImage(props: { source: ImageSource; label: string; description?: string; testID: string; thumbnail?: boolean }) {
  const scope = ThreadScopeContext();
  const { src } = chatImage(() => {
    const threadId = scope.threadId();
    const envId = scope.envId();
    if (!threadId || !envId) return null;
    const source = props.source;
    return "path" in source ? { kind: "workspace", envId, threadId, path: source.path }
      : { kind: "tool", envId, threadId, ...source };
  });

  return (
    <View
      class="min-w-0 justify-center"
      classList={{ "h-[120px] w-[168px] shrink-0 rounded-(--radius-box) bg-surface-1 p-2": props.thumbnail === true, "h-[256px] w-full": !props.thumbnail }}
    >
      <If when={src()} else={<If when={src() === null}><Txt size="small" tone="4">{t("detail.imageUnavailable")}</Txt></If>}>
        {(image) => (
          <ImagePreview src={image()} name={props.label} testID={scopedTestId(scope, props.testID)} fill>
            <Image
              testID={scopedTestId(scope, props.testID)}
              src={image()}
              role="image"
              accessibilityLabel={props.label}
              accessibilityDescription={props.description}
              class="h-full w-full rounded-(--radius-glyph)"
              style={{ objectFit: "contain" }}
            />
          </ImagePreview>
        )}
      </If>
    </View>
  );
}

function ViewedImage(props: { path: string; thumbnail?: boolean }) {
  return (
    <OutputImage
      source={{ path: props.path }}
      label={props.path}
      testID={props.thumbnail ? "viewed-image-thumbnail" : "viewed-image"}
      thumbnail={props.thumbnail}
    />
  );
}

function ViewedImages(props: { itemIds: string[] }) {
  const scope = ThreadScopeContext();
  const paths = () => [...new Set(props.itemIds.flatMap(id => {
    const image = scope.item(id)?.viewedImage;
    return image ? [image] : [];
  }))];
  return (
    <If when={paths().length > 0}>
      <Scroll horizontal class="mt-1 max-h-[160px] w-full" contentClass="flex-row gap-2" scrollbar={false}>
        <Each of={paths()}>{(path) => <ViewedImage path={path()} thumbnail />}</Each>
      </Scroll>
    </If>
  );
}

function SearchResults(props: { value: ItemView }) {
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
                    <Pressable shape="inline" label={label()} onPress={() => openLink(url())}>
                      <View class="min-w-0 flex-row items-center gap-1">
                        <Txt size="step" tone="2" hoverTone="1" shrink>{label()}</Txt>
                        <Icon name="external" size={14} tone="3" />
                      </View>
                    </Pressable>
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
  return (
    <View class="gap-2">
      <If when={props.value.images.length > 0}>
        <View class="gap-1.5" testID="tool-image">
          <Each of={props.value.images} key="index">
            {(image, index) => (
              <OutputImage
                source={{ itemId: props.value.itemId, index: index(), updatedAt: props.value.updatedAt }}
                label={props.value.images.length === 1
                  ? t("detail.toolOutputImage")
                  : t("detail.toolOutputImageNumber", { index: index() + 1 })}
                description={image().mimeType}
                testID="tool-output-image"
              />
            )}
          </Each>
          <Txt size="small" tone="4">
            {props.value.images[0]?.mimeType ?? t("detail.image")}
          </Txt>
        </View>
      </If>
      <If when={props.value.webResults.length > 0}><SearchResults value={props.value} /></If>
      <If when={props.value.pushHookApprovalUnavailable} else={
        <If when={props.value.preview.trim().length > 0}><StructuredOutput text={props.value.preview} /></If>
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
    <FileFrame testID="tool-file-edit">
      <FileHeader path={path()} label={path()} canOpen={!path().startsWith("/") && props.value.action !== "delete"} line={props.value.hunks[0]?.newStart} />
      <View class="py-1">
        <DiffBlock hunks={props.value.hunks} />
      </View>
    </FileFrame>
  );
}

function CommandResult(props: { value: ItemView; output: CommandOutputView | undefined; command: boolean }) {
  return (
    <>
      <If when={props.command}><ShellCommand command={props.value.command} /></If>
      <If when={props.output}>
        {(output) => (
          <>
            <If when={isSilent(output())} else={<CommandOutput head={output().head} tail={output().tail} omitted={output().omitted} />}>
              <If when={!isRunning(props.value) && !output().error}>
                <Txt size="code" tone="4" italic>{t("detail.noOutput")}</Txt>
              </If>
            </If>
            <If when={output().error}>{(error) => <Txt size="small" tone="warning">{failureText(error())}</Txt>}</If>
          </>
        )}
      </If>
    </>
  );
}

export function StepDetail(props: { value: ItemView; withCommand?: boolean }) {
  const scope = ThreadScopeContext();
  const kind = () => props.value.kind;
  const output = shownOutput(() => props.value);
  const followed = computed<string | null>((id) => {
    const { itemId, status } = props.value;
    return kind() === "execCommand" && (status === "running" || id === itemId) ? itemId : null;
  });
  const follow = () => (followed() === null ? undefined : `${output()?.head ?? ""}${output()?.tail ?? ""}`);
  return (
    <If when={kind() !== "userMsg"}>
      <ToolDetail media={!!props.value.viewedImage || props.value.images.length > 0} follow={follow()}>
        <If when={kind() === "system"}>
          <Txt size="step" tone="2">{props.value.systemDetail}</Txt>
        </If>
        <If when={kind() === "thought"}>
          <Markdown text={props.value.text} size="small" resolveImage={threadImageResolver(scope.envId(), scope.threadId())} />
        </If>
        <If when={kind() === "plan"}><PlanList value={props.value} /></If>
        <If when={props.value.viewedImage}>{(path) => <ViewedImage path={path()} />}</If>
        <If when={kind() === "readSearch" && (props.value.preview || props.value.locations.length > 0)}>
          <ReadResult value={props.value} />
        </If>
        <If when={kind() === "generic"}><GenericDetail value={props.value} /></If>
        <If when={kind() === "editDiff"}><EditResult value={props.value} /></If>
        <If when={kind() === "execCommand"}><CommandResult value={props.value} output={output()} command={props.withCommand !== false} /></If>
        <If when={kind() === "question"}><Txt size="small" tone="3">{answerSummary(props.value)}</Txt></If>
      </ToolDetail>
    </If>
  );
}

export function ItemStep(props: { itemId: string; nested: boolean; tail: boolean }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  return (
    <If when={value()}>
      {(current) => {
        const approval = () => approvalFor(current());
        const key = () => itemKey(props.itemId);
        const open = () => isProviderFailure(current()) !== isExpanded(scope.threadId(), key());
        const text = computed(() => describeItem(current(), approval(), open(), props.tail));
        const shown = () => open() && text().expandable;
        return (
          <View class="relative w-full" classList={{ "pl-4": props.nested }}>
            <If when={props.nested}>
              <View class="absolute -top-0.5 bottom-0 left-3 w-px bg-line-1" />
            </If>
            <StepLine
              testID={scopedTestId(scope, `step-${props.itemId}`)}
              icon={stepIcons[current().kind](current())}
              text={text()}
              active={props.tail}
              open={shown()}
              onToggle={text().expandable ? () => toggleExpanded(scope.threadId(), key()) : undefined}
            />
            <If when={shown()}><StepDetail value={current()} /></If>
          </View>
        );
      }}
    </If>
  );
}

export function ExploredStep(props: { rowKey: string; itemIds: string[]; open: boolean; tail: boolean }) {
  const scope = ThreadScopeContext();
  const values = computed(() => props.itemIds.map((id) => scope.item(id)).filter((value): value is ItemView => value !== undefined));
  const approval = () => approvals().find((entry) => entry.itemId != null && props.itemIds.includes(entry.itemId));
  const text = computed(() => exploredSummary(values(), approval(), props.tail, props.open));
  const active = () => activeItem(values(), approval(), props.tail);
  const icon = (): IconName => {
    const item = active();
    return item ? stepIcons[item.kind](item) : "tool";
  };
  return (
    <View>
      <StepLine
        testID={scopedTestId(scope, "trace-segment")}
        icon={icon()}
        text={text()}
        active={props.tail}
        open={props.open}
        onToggle={() => toggleExpanded(scope.threadId(), props.rowKey)}
      />
      <If when={!props.open}><ViewedImages itemIds={props.itemIds} /></If>
    </View>
  );
}

const turnHeader = "w-full flex-row items-center gap-2.5";

export function WorkedStep(props: { rowKey: string; durationMs: number; open: boolean; itemIds: string[] }) {
  const scope = ThreadScopeContext();
  return (
    <View class="w-full">
      <View class={turnHeader}>
        <StepLine
          testID={scopedTestId(scope, "worked")}
          text={{ verb: t("step.worked"), object: formatDuration(props.durationMs), live: false, expandable: true }}
          open={props.open}
          onToggle={() => toggleExpanded(scope.threadId(), props.rowKey)}
        />
        <View class="h-px min-w-0 flex-1 bg-line-1" />
      </View>
      <If when={!props.open}><ViewedImages itemIds={props.itemIds} /></If>
    </View>
  );
}

export function ThinkingStep() {
  const scope = ThreadScopeContext();
  return (
    <StepLine testID={scopedTestId(scope, "thinking")} icon="chat" active text={{ verb: t("step.thinking"), live: true, expandable: false }} />
  );
}

export function WorkingStep(props: { startedAt: number }) {
  const scope = ThreadScopeContext();
  const now = signal(Date.now());
  pending().every(1000, () => now.set(Date.now()));
  const waiting = () => approvalsFor(scope.threadId(), scope.envId()).length > 0;
  return (
    <View class={turnHeader}>
      <View testID={scopedTestId(scope, "working")} class="flex-row items-center gap-1 py-px">
        <Txt size="step" weight="medium" tone={waiting() ? "warning" : "2"} lines={1}>
          {waiting() ? t("step.awaitingApproval") : t("state.working")}
        </Txt>
        <Txt size="step" tone="4">{t("list.dot")}</Txt>
        <Txt size="step" tone="3" tabular>
          {formatElapsed(now() - props.startedAt)}
        </Txt>
      </View>
      <View class="h-px min-w-0 flex-1 bg-line-1" />
    </View>
  );
}

const resetTexts: Record<ContextResetReason, () => string> = {
  userRequested: () => t("thread.newContext"),
  resumeFailed: () => t("thread.newContextResumeFailed"),
};

export function ContextRule(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const reason = () => scope.item(props.itemId)?.resetReason ?? "userRequested";
  return (
    <View class="flex-row items-center gap-3">
      <View class="h-px flex-1 bg-line-1" />
      <Txt size="small" tone="4">
        {resetTexts[reason()]()}
      </Txt>
      <View class="h-px flex-1 bg-line-1" />
    </View>
  );
}
