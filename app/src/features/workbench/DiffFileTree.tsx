import { computed, Scroll, View, type JSX } from "nsh";
import type { DiffFile } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import type { Tone } from "../../ui/styles";
import { Icon } from "../../ui/Icon";
import { groupDiffFiles } from "./fileTree";
import { scrollbarTheme } from "../../ui/scrollbar";

export const fileMarks: Record<DiffFile["status"], { letter: string; tone: Tone }> = {
  added: { letter: "A", tone: "success" },
  modified: { letter: "M", tone: "warning" },
  deleted: { letter: "D", tone: "destructive" },
  renamed: { letter: "R", tone: "warning" },
  copied: { letter: "C", tone: "success" },
};

export function WorkbenchDiffFileTree(props: { files: Pick<DiffFile, "path" | "status">[]; onPick: (path: string) => void }) {
  const rows = computed(() => groupDiffFiles(props.files));
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel testID="diff-tree" class="min-h-0 flex-1">
      <VirtualRows each={rows()} keyExtractor={(row) => row.kind === "directory" ? `dir:${row.path}` : `file:${row.file.path}`} estimatedItemSize={28}>
        {(row) => {
          const directory = () => { const value = row(); return value.kind === "directory" ? value.path : undefined; };
          const item = () => { const value = row(); return value.kind === "file" ? value : undefined; };
          return <>
            <If when={directory()}>
              {(path) => <View class="h-7 min-w-0 flex-row items-center gap-2 px-3">
                <Icon name="folder" size={14} tone="4" />
                <Txt size="small" tone="3" lines={1} middle grow>{path()}</Txt>
              </View>}
            </If>
            <If when={item()}>
              {(entry) => <Pressable shape="row" label={entry().file.path} tooltip={<Tip label={entry().file.path} />}
                testID={`diff-tree-${entry().file.path}`} onPress={() => props.onPick(entry().file.path)}>
                <View class="h-7 min-w-0 flex-row items-center gap-2 pl-[34px] pr-3">
                  <Txt size="small" lines={1} middle grow>{entry().name}</Txt>
                  <Txt size="small" tone={fileMarks[entry().file.status].tone}>{fileMarks[entry().file.status].letter}</Txt>
                </View>
              </Pressable>}
            </If>
          </>;
        }}
      </VirtualRows>
    </Scroll>
  );
}

export function DiffFileTree(props: {
  files: DiffFile[]; onPick: (path: string) => void; narrow?: boolean; leading?: boolean; fill?: boolean; accessory?: (file: DiffFile) => JSX.Element;
}) {
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel testID="diff-tree" class="shrink-0" classList={{
      "h-full w-[180px] border-l border-line-1": !props.narrow && !props.leading && !props.fill,
      "max-h-36 border-b border-line-1 @[480px]:h-full @[480px]:max-h-none @[480px]:w-[180px] @[480px]:border-b-0 @[480px]:border-r": props.leading === true,
      "max-h-36 border-b border-line-1": props.narrow === true && !props.leading,
      "min-h-0 min-w-0 flex-1": props.fill === true,
    }} contentClass="p-1.5">
      <VirtualRows each={props.files} keyExtractor={(file) => file.path} estimatedItemSize={28} contentClass="gap-0.5">
        {(file) => (
          <View class="min-w-0 flex-row items-center">
            <Pressable shape={props.accessory ? "fill" : "row"} label={file().path}
              testID={`diff-tree-${file().path}`} onPress={() => props.onPick(file().path)}>
              <View class="h-7 min-w-0 flex-1 flex-row items-center gap-1.5 px-2">
                <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
                  {file().path}
                </Txt>
                <Txt size="small" tone={fileMarks[file().status].tone}>
                  {fileMarks[file().status].letter}
                </Txt>
              </View>
            </Pressable>
            {props.accessory?.(file())}
          </View>
        )}
      </VirtualRows>
    </Scroll>
  );
}
