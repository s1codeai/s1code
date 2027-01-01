import { colorScheme, computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { corner } from "../../ui/control";
import { DownloadButton, downloadFile, type AttachmentSubject } from "./openFile";
import { IconButton } from "../../ui/IconButton";
import { openRenderedPage, type WorkbenchPane } from "../../shared/panes";
import { rememberRecent } from "../../lib/collections";
import { snapshotResource } from "../../lib/snapshot";
import { isOnline } from "../../store/session";
import { htmlRenderRead, recentHtml } from "../../store/threads";
import { RenderFrame } from "../../ui/RenderFrame";
import { MenuItem } from "../../ui/Menu";
import { dismissResult, framePointer, ResultFrame } from "../../ui/Result";
import { clampHeight, RENDER_MAX_FIT_HEIGHT, renderDocument } from "../../ui/renderPage";
import { Skeleton, SkeletonBar } from "../../ui/Skeleton";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "./scope";

const heights = new Map<string, number>();

function htmlFile(envId: string, threadId: string, id: string, title: string): AttachmentSubject {
  return { kind: "attachment", envId, threadId, attachment: {
    id, kind: "file", name: `${title}.html`, mimeType: "text/html", sizeBytes: 0,
  } };
}

function useHtml(envId: () => string | null, threadId: () => string | null, attachmentId: () => string | undefined) {
  const identity = computed(() => {
    const env = envId();
    const thread = threadId();
    const id = attachmentId();
    return env && thread && id ? JSON.stringify([env, thread, id]) : null;
  });
  const online = computed(() => isOnline(envId() ?? ""));
  const page = snapshotResource(identity, (key) => {
    const saved = recentHtml(key);
    return saved == null ? null : { value: saved, fresh: true };
  }, async (key) => {
    const env = envId();
    const thread = threadId();
    const id = attachmentId();
    const html = env && thread && id ? await htmlRenderRead(env, thread, id, key) : null;
    if (html == null) throw new Error("HTML attachment unavailable");
    return html;
  }, { online });
  const document = computed(() => {
    const html = page();
    return html === undefined ? null : renderDocument(html, colorScheme(), { watch: true });
  });
  return { identity, page, document };
}

function PageSkeleton() {
  return (
    <Skeleton class="gap-3 p-4">
      <SkeletonBar class="h-3 w-2/5" />
      <SkeletonBar class="h-2.5 w-4/5" fill="soft" />
      <SkeletonBar class="h-2.5 w-3/5" fill="soft" />
    </Skeleton>
  );
}

export function HtmlRenderPanel(props: { pane: Omit<Extract<WorkbenchPane, { kind: "render" }>, "id" | "kind"> }) {
  const { page, document } = useHtml(() => props.pane.envId, () => props.pane.threadId, () => props.pane.attachmentId);
  const height = signal(0);
  const unavailable = () => <Txt size="small" tone="3">{t("render.pageUnavailable", { title: props.pane.title })}</Txt>;
  return (
    <View testID="render-panel" class="relative min-h-0 min-w-0 flex-1" onLayout={({ bounds }) => height.set(bounds.size.height)}>
      <If when={height() > 0 ? document() : null} else={<If when={page.error()} else={<PageSkeleton />}>{unavailable()}</If>}>
        {(html) => <RenderFrame testID="render-panel-frame" document={html()} label={props.pane.title} height={height()} fill scrollable fallback={unavailable()} />}
      </If>
      <View class={`absolute right-2.5 top-2 bg-raised shadow-sm ${corner.compact}`}>
        <DownloadButton testID="render-panel-download" subject={htmlFile(props.pane.envId, props.pane.threadId, props.pane.attachmentId, props.pane.title)} />
      </View>
    </View>
  );
}

export function HtmlRenderBlock(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const pointer = framePointer();
  const snapshot = signal<{ key: string; text: string } | null>(null);
  const render = () => scope.item(props.itemId)?.htmlRender ?? null;
  const { identity, page, document } = useHtml(scope.envId, scope.threadId, () => render()?.attachmentId);
  const height = () => heights.get(identity() ?? "") ?? render()?.height ?? 0;
  const title = () => render()?.title ?? "";
  const quote = () => {
    const source = t("result.htmlReference", { title: title(), id: render()?.attachmentId ?? "" });
    const value = snapshot();
    return value && value.key === identity() ? `${source}\n${value.text}` : source;
  };
  const unavailable = () => (
    <Txt testID={scopedTestId(scope, "render-unavailable")} size="small" tone="3" lines={1}>
      {t("render.pageUnavailable", { title: title() })}
    </Txt>
  );
  const openPanel = () => {
    const ref = scope.selection();
    const id = render()?.attachmentId;
    if (ref && id) openRenderedPage(ref, id, title());
  };
  return (
    <ResultFrame frameID={scopedTestId(scope, `render-${props.itemId}`)} class="w-full" shown={!!identity() && !page.error()}
      title={title()} format="html" testID={scopedTestId(scope, "render")} pinned={pointer.hovered()}
      download={() => void downloadFile(htmlFile(scope.envId() ?? "", scope.threadId() ?? "", render()?.attachmentId ?? "", title()))}
      quoteText={quote}
      preview={size => (
        <If when={document()} else={<If when={page.error()} else={<PageSkeleton />}>{unavailable()}</If>}>
          {(html) => <RenderFrame testID={scopedTestId(scope, "render-enlarged")} document={html()} label={title()}
            height={size().height} fill scrollable onEscape={dismissResult} fallback={unavailable()} />}
        </If>
      )}
      buttons={<IconButton icon="workbench" label={t("browser.openPanel")} size="small" testID={scopedTestId(scope, "render-open-panel")} onPress={openPanel} />}
      items={<MenuItem icon="workbench" label={t("browser.openPanel")} testID={scopedTestId(scope, "render-menu-open-panel")} onSelect={openPanel} />}
    >
      <If
        when={document()}
        else={
          <If when={page.error() !== undefined && !page.loading()}
            else={<View testID={scopedTestId(scope, "render-loading")} class="overflow-hidden" style={{ height: clampHeight(height(), RENDER_MAX_FIT_HEIGHT) }}><PageSkeleton /></View>}>
            {unavailable()}
          </If>
        }
      >
        {(html) => (
          <RenderFrame
            testID={scopedTestId(scope, "render-frame")}
            onHoverChange={pointer.change}
            onQuoteChange={text => {
              const key = identity();
              snapshot.set(key && text ? { key, text } : null);
            }}
            document={html()}
            label={title()}
            height={height()}
            onHeight={(value) => {
              const key = identity();
              if (key) rememberRecent(heights, key, value, 200);
            }}
            fitHeight={RENDER_MAX_FIT_HEIGHT}
            scrollable
            fallback={unavailable()}
          />
        )}
      </If>
    </ResultFrame>
  );
}
