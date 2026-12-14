import { colorScheme, resource, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import mermaidUrl from "../../assets/mermaid/mermaid.tiny.txt?url";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { IconButton } from "./IconButton";
import { RenderFrame } from "./RenderFrame";
import { mermaidDocument } from "./renderPage";
import { well } from "./styles";

export const MERMAID = "mermaid";

const DIAGRAM_HEIGHT = 160;
const ENLARGED_HEIGHT = 640;

let library: Promise<string> | undefined;

function mermaidLibrary(): Promise<string> {
  const loading = library ?? fetch(mermaidUrl).then((response) => {
    if (!response.ok) throw new Error(`mermaid library: HTTP ${response.status}`);
    return response.text();
  });
  library = loading;
  loading.catch(() => {
    if (library === loading) library = undefined;
  });
  return loading;
}

export function MermaidBlock(props: { code: string; streaming: boolean; codeView: (code: string) => JSX.Element }) {
  const showCode = signal(false);
  const failed = signal<string | null>(null);
  const enlarged = signal(false);
  const ready = () => !props.streaming && props.code.trim() !== "" && failed() !== props.code;
  const diagram = () => ready() && !showCode();
  const loaded = resource(() => ready() && (diagram() || enlarged()), () => mermaidLibrary());
  const source = () => (loaded.error() === undefined ? loaded() : undefined);
  const page = (fill: boolean) => {
    const text = source();
    return text === undefined ? null : mermaidDocument(props.code, text, colorScheme(), fill);
  };
  const fail = () => {
    enlarged.set(false);
    failed.set(props.code);
  };
  const code = () => props.codeView(props.code);
  return (
    <View testID="mermaid-block" class="my-1 w-full gap-1">
      <If when={ready() && loaded.error() === undefined}>
        <View class="flex-row items-center justify-end gap-0.5">
          <Button
            size="small"
            label={showCode() ? t("render.showDiagram") : t("render.showCode")}
            testID="mermaid-toggle"
            onPress={() => showCode.update((shown) => !shown)}
          />
          <If when={diagram()}>
            <IconButton icon="maximize" size={24} iconSize={14} label={t("render.enlarge")} testID="mermaid-enlarge"
              onPress={() => enlarged.set(true)} />
          </If>
        </View>
      </If>
      <If when={diagram() && loaded.error() === undefined} else={<View testID="mermaid-code">{code()}</View>}>
        <View class={`w-full overflow-hidden ${well}`}>
          <If when={page(false)} else={<View testID="mermaid-loading" style={{ height: DIAGRAM_HEIGHT }} />}>
            {(document) => (
              <RenderFrame
                testID="mermaid-diagram"
                document={document()}
                label={t("render.diagram")}
                height={DIAGRAM_HEIGHT}
                fallback={<View testID="mermaid-code">{code()}</View>}
                onEmpty={fail}
              />
            )}
          </If>
        </View>
      </If>
      <Dialog
        open={enlarged()}
        title={t("render.diagram")}
        dismissLabel={t("common.close")}
        size="canvas"
        testID="mermaid-dialog"
        onOpenChange={(open) => enlarged.set(open)}
      >
        <If when={enlarged() ? page(true) : null}>
          {(document) => (
            <RenderFrame
              testID="mermaid-enlarged"
              document={document()}
              label={t("render.diagram")}
              height={ENLARGED_HEIGHT}
              scrollable
              fallback={code()}
              onEmpty={fail}
            />
          )}
        </If>
      </Dialog>
    </View>
  );
}
