import { colorScheme, resource, View } from "nsh";
import { t } from "nsh/i18n";
import { isOnline } from "../../store/session";
import { htmlRenderRead } from "../../store/threads";
import { RenderFrame } from "../../ui/RenderFrame";
import { clampHeight, RENDER_MAX_FIT_HEIGHT, renderDocument } from "../../ui/renderPage";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function HtmlRenderBlock(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const render = () => scope.item(props.itemId)?.htmlRender ?? null;
  const page = resource(
    () => {
      const envId = scope.envId();
      const threadId = scope.threadId();
      const id = render()?.attachmentId;
      return envId && threadId && id && isOnline(envId) ? { envId, threadId, id } : null;
    },
    async ({ envId, threadId, id }) => {
      const html = await htmlRenderRead(envId, threadId, id);
      if (html === null) throw new Error(`html render ${id} is unavailable`);
      return html;
    },
  );
  const document = () => {
    const html = page();
    return html === undefined ? null : renderDocument(html, colorScheme(), { watch: true });
  };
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
            else={<View testID={scopedTestId(scope, "render-loading")} style={{ height: clampHeight(render()?.height ?? 0) }} />}>
            {unavailable()}
          </If>
        }
      >
        {(html) => (
          <RenderFrame
            testID={scopedTestId(scope, "render-frame")}
            document={html()}
            label={title()}
            height={render()?.height ?? 0}
            fitHeight={RENDER_MAX_FIT_HEIGHT}
            scrollable
            fallback={unavailable()}
          />
        )}
      </If>
    </View>
  );
}
