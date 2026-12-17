import { colorScheme, computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { rememberRecent } from "../../lib/collections";
import { watch } from "../../lib/reactive";
import { isOnline } from "../../store/session";
import { htmlRenderRead, recentHtml } from "../../store/threads";
import { RenderFrame } from "../../ui/RenderFrame";
import { framePointer, ResultActions } from "../../ui/Result";
import { clampHeight, RENDER_MAX_FIT_HEIGHT, renderDocument } from "../../ui/renderPage";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "./scope";

const heights = new Map<string, number>();

export function HtmlRenderBlock(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const pointer = framePointer();
  const snapshot = signal<{ key: string; text: string } | null>(null);
  const render = () => scope.item(props.itemId)?.htmlRender ?? null;
  const identity = computed(() => {
    const env = scope.envId();
    const thread = scope.threadId();
    const id = render()?.attachmentId;
    return env && thread && id ? JSON.stringify([env, thread, id]) : null;
  });
  const height = () => heights.get(identity() ?? "") ?? render()?.height ?? 0;
  const online = computed(() => isOnline(scope.envId() ?? ""));
  const page = resource(identity, (key) => {
    const saved = recentHtml(key);
    if (saved != null) return { key, html: saved };
    if (!online()) return null;
    const env = scope.envId();
    const thread = scope.threadId();
    const id = render()?.attachmentId;
    if (!env || !thread || !id) throw new Error("HTML attachment unavailable");
    return htmlRenderRead(env, thread, id, key).then((html) => {
      if (html == null) throw new Error("HTML attachment unavailable");
      return { key, html };
    });
  });
  watch(online, (ready) => {
    if (ready && identity() && !page.loading() && page()?.key !== identity()) page.refetch();
  });
  const document = computed(() => {
    const current = page();
    return current && current.key === identity() ? renderDocument(current.html, colorScheme(), { watch: true }) : null;
  });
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
  return (
    <View testID={scopedTestId(scope, `render-${props.itemId}`)} class="group relative w-full">
      <If
        when={document()}
        else={
          <If when={page.error() !== undefined && !page.loading()}
            else={<View testID={scopedTestId(scope, "render-loading")} style={{ height: clampHeight(height(), RENDER_MAX_FIT_HEIGHT) }} />}>
            {unavailable()}
          </If>
        }
      >
        {(html) => (
          <>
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
            <ResultActions title={title()} format="html" testID={scopedTestId(scope, "render")} pinned={pointer.hovered()}
              quoteText={quote}
              preview={size => (
                <RenderFrame testID={scopedTestId(scope, "render-enlarged")} document={html()} label={title()}
                  height={size().height} fitHeight={size().height} scrollable fallback={unavailable()} />
              )} />
          </>
        )}
      </If>
    </View>
  );
}
