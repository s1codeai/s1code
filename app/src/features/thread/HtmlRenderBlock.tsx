import { colorScheme, computed, resource, View } from "nsh";
import { t } from "nsh/i18n";
import { isOnline } from "../../store/session";
import { htmlRenderRead, recentHtml } from "../../store/threads";
import { RenderFrame } from "../../ui/RenderFrame";
import { clampHeight, RENDER_MAX_FIT_HEIGHT, renderDocument } from "../../ui/renderPage";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "./scope";

const heights = new Map<string, number>();

function rememberHeight(key: string, height: number) {
  heights.delete(key);
  heights.set(key, height);
  const oldest = heights.keys().next();
  if (heights.size > 200 && !oldest.done) heights.delete(oldest.value);
}

export function HtmlRenderBlock(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const render = () => scope.item(props.itemId)?.htmlRender ?? null;
  const identity = computed(() => {
    const env = scope.envId();
    const thread = scope.threadId();
    const id = render()?.attachmentId;
    return env && thread && id ? JSON.stringify([env, thread, id]) : null;
  });
  const height = () => heights.get(identity() ?? "") ?? render()?.height ?? 0;
  const page = resource(() => {
    const key = identity();
    return key && isOnline(scope.envId() ?? "") ? key : null;
  }, (key) => {
    const saved = recentHtml(key);
    if (saved != null) return { key, html: saved };
    const env = scope.envId();
    const thread = scope.threadId();
    const id = render()?.attachmentId;
    if (!env || !thread || !id) throw new Error("HTML attachment unavailable");
    return htmlRenderRead(env, thread, id, key).then((html) => {
      if (html == null) throw new Error("HTML attachment unavailable");
      return { key, html };
    });
  });
  const document = computed(() => {
    const current = page();
    return current && current.key === identity() ? renderDocument(current.html, colorScheme(), { watch: true }) : null;
  });
  const title = () => render()?.title ?? "";
  const unavailable = () => (
    <Txt testID={scopedTestId(scope, "render-unavailable")} size="small" tone="3" lines={1}>
      {t("render.pageUnavailable", { title: title() })}
    </Txt>
  );
  return (
    <View testID={scopedTestId(scope, `render-${props.itemId}`)} class="w-full">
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
          <RenderFrame
            testID={scopedTestId(scope, "render-frame")}
            document={html()}
            label={title()}
            height={height()}
            onHeight={(value) => {
              const key = identity();
              if (key) rememberHeight(key, value);
            }}
            fitHeight={RENDER_MAX_FIT_HEIGHT}
            scrollable
            fallback={unavailable()}
          />
        )}
      </If>
    </View>
  );
}
