import { View } from "nsh";
import { t } from "nsh/i18n";
import type { HunkView } from "../../store/client";
import { Txt } from "../../ui/Txt";

type DiffRow = { kind: "hunk" | "add" | "del" | "same"; number: string; text: string };

function diffRows(hunks: HunkView[]): DiffRow[] {
  const rows: DiffRow[] = [];
  for (const hunk of hunks) {
    rows.push({
      kind: "hunk",
      number: "",
      text: t("diff.hunk", { oldStart: hunk.oldStart, oldLines: hunk.oldLines, newStart: hunk.newStart, newLines: hunk.newLines }),
    });
    let oldLine = hunk.oldStart;
    let newLine = hunk.newStart;
    for (const line of hunk.lines) {
      const mark = line.charAt(0);
      const text = line.slice(1);
      if (mark === "+") {
        rows.push({ kind: "add", number: String(newLine), text });
        newLine += 1;
      } else if (mark === "-") {
        rows.push({ kind: "del", number: String(oldLine), text });
        oldLine += 1;
      } else {
        rows.push({ kind: "same", number: String(newLine), text });
        oldLine += 1;
        newLine += 1;
      }
    }
  }
  return rows;
}

export function DiffBlock(props: { hunks: HunkView[]; testID?: string }) {
  return (
    <View testID={props.testID} class="w-full py-[5px]">
      <Each of={diffRows(props.hunks)} key="index">
        {(row) => (
          <View
            class="w-full flex-row"
            classList={{ "bg-success/10": row().kind === "add", "bg-destructive/10": row().kind === "del" }}
          >
            <View class="w-[38px] shrink-0 items-end pr-2">
              <Txt size="code" tone="4" tabular>
                {row().number}
              </Txt>
            </View>
            <Txt size="code" tone={row().kind === "hunk" ? "4" : "2"} lines={1} grow>
              {row().text}
            </Txt>
          </View>
        )}
      </Each>
    </View>
  );
}
