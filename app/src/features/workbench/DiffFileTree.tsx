import { computed, View, type JSX } from "nsh";
import type { DiffFile } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { ScrollRows } from "../../ui/VirtualRows";
import type { Tone } from "../../ui/styles";
import { Icon } from "../../ui/Icon";
import { ContextMenu, OwnItems } from "../../ui/Menu";
import { groupDiffFiles } from "./fileTree";

export const fileMarks: Record<DiffFile["status"], { letter: string; tone: Tone }> = {
  added: { letter: "A", tone: "success" },
  modified: { letter: "M", tone: "warning" },
  deleted: { letter: "D", tone: "destructive" },
  renamed: { letter: "R", tone: "warning" },
  copied: { letter: "C", tone: "success" },
};

type TreeFile = Pick<DiffFile, "path" | "status">;

export function DiffFileTree<T extends TreeFile>(props: { files: T[]; place: string; onPick: (path: string) => void; accessory?: (file: T) => JSX.Element; items: (file: T) => JSX.Element }) {
  const rows = computed(() => groupDiffFiles(props.files));
  return (
    <ScrollRows testID="diff-tree" each={rows()} keyExtractor={(row) => row.kind === "directory" ? `dir:${row.path}` : `file:${row.file.path}`}
      estimatedItemSize={28} place={props.place}>
      {(row) => {
        const directory = () => { const value = row(); return value.kind === "directory" ? value.path : undefined; };
        const item = () => { const value = row(); return value.kind === "file" ? value : undefined; };
        return <>
          <If when={directory()}>
            {(path) => <View class="h-7 min-w-0 flex-row items-center gap-2 px-2">
              <Icon name="folder" tone="4" />
              <Txt size="small" tone="3" lines={1} middle grow>{path()}</Txt>
            </View>}
          </If>
          <If when={item()}>
            {(entry) => <View class="min-w-0 flex-row items-center" classList={{ "pr-1.5": props.accessory !== undefined }}>
              <View class="min-w-0 flex-1">
                <ContextMenu trigger={
                  <Pressable shape="row" label={entry().file.path} tooltip={<Tip label={entry().file.path} />}
                    testID={`diff-tree-${entry().file.path}`} onPress={() => props.onPick(entry().file.path)}>
                    <View class="h-7 min-w-0 flex-row items-center gap-2 pl-8 pr-2">
                      <Txt size="small" lines={1} middle grow>{entry().name}</Txt>
                      <Txt size="small" tone={fileMarks[entry().file.status].tone}>{fileMarks[entry().file.status].letter}</Txt>
                    </View>
                  </Pressable>
                }>
                  <OwnItems of={entry().file} items={props.items} />
                </ContextMenu>
              </View>
              {props.accessory?.(entry().file)}
            </View>}
          </If>
        </>;
      }}
    </ScrollRows>
  );
}
