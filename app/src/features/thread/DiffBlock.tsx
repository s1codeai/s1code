import { View } from "nsh";
import { t } from "nsh/i18n";
import type { HunkView } from "../../store/types";
import { DiffLine } from "./DiffLine";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";

type DiffRow = { kind: "hunk" | "add" | "del" | "same"; number: string; marker: string; text: string };

function header(hunk: HunkView) {
  return t("diff.hunk", { oldStart: hunk.oldStart, oldLines: hunk.oldLines, newStart: hunk.newStart, newLines: hunk.newLines });
}

export function diffText(hunks: HunkView[]): string {
  return hunks.flatMap(hunk => [header(hunk), ...hunk.lines]).join("\n");
}

function diffRows(hunks: HunkView[]): DiffRow[] {
  const rows: DiffRow[] = [];
  for (const hunk of hunks) {
    rows.push({
      kind: "hunk",
      number: "",
      marker: "",
      text: header(hunk),
    });
    let oldLine = hunk.oldStart;
    let newLine = hunk.newStart;
    for (const line of hunk.lines) {
      const mark = line.charAt(0);
      const text = line.slice(1);
      if (mark === "+") {
        rows.push({ kind: "add", number: String(newLine), marker: mark, text });
        newLine += 1;
      } else if (mark === "-") {
        rows.push({ kind: "del", number: String(oldLine), marker: mark, text });
        oldLine += 1;
      } else {
        rows.push({ kind: "same", number: String(newLine), marker: "", text });
        oldLine += 1;
        newLine += 1;
      }
    }
  }
  return rows;
}

export function DiffBlock(props: { hunks: HunkView[]; testID?: string }) {
  return (
    <View testID={props.testID} class="w-full">
      <VirtualRows each={diffRows(props.hunks)} keyExtractor="index" estimatedItemSize={19}>
        {(row) => (
          <If when={row().kind === "hunk"}
            else={
              <DiffLine change={row().kind}>
                <View class="min-w-8 shrink-0 items-end pr-1">
                  <Txt size="code" tone="3" tabular>{row().number}</Txt>
                </View>
                <View class="w-4 shrink-0 items-center">
                  <Txt size="code" tone="3">{row().marker}</Txt>
                </View>
                <Txt size="code" tone="2" grow>{row().text}</Txt>
              </DiffLine>
            }
          >
            <View class="py-1"><Txt size="code" tone="3">{row().text}</Txt></View>
          </If>
        )}
      </VirtualRows>
    </View>
  );
}
