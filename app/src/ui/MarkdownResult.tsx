import { computed, signal, View, type Signal } from "nsh";
import { TextView, type TextViewCodeBlock, type TextViewDocument, type TextViewProps, type TextViewTable } from "nsh/base";
import { t } from "nsh/i18n";
import { CodeView } from "./CodeView";
import { IconButton } from "./IconButton";
import { Popover } from "./Popover";
import { ResultActions, ResultFrame, ResultItems, type ResultProps } from "./Result";
import { well } from "./styles";
import { Switch } from "./Switch";
import { Txt } from "./Txt";

function resultTitle(label: string, detail?: string) {
  const value = detail?.replace(/\s+/g, " ").trim();
  if (!value) return label;
  const short = Array.from(value).slice(0, 40).join("");
  return `${label} · ${short}${short.length < value.length ? "…" : ""}`;
}

export type CodeLook = { wrap: Signal<boolean>; numbers: Signal<boolean> };
export const codeLook = (block: TextViewCodeBlock): CodeLook => ({ wrap: signal(block.wrap === true), numbers: signal(true) });

export function CodeResult(props: { block: TextViewCodeBlock; look: CodeLook; small: boolean }) {
  const options = signal(false);
  const result = (): ResultProps => ({
    title: resultTitle(t("result.code"), props.block.language), format: "code", testID: "code-block", text: () => props.block.code,
  });
  const body = (enlarged = false) => (
    <View class={`overflow-hidden py-2.5 ${well}`} classList={{ "pl-2": !props.look.numbers() }}>
      <CodeView
        text={props.block.code}
        path={props.block.language ?? ""}
        inline={props.small ? "small" : "body"}
        enlarged={enlarged}
        lineNumbers={props.look.numbers()}
        wrap={props.look.wrap()}
        menu={(selected) => <ResultItems {...result()} selected={selected} />}
      />
    </View>
  );
  return (
    <ResultFrame {...result()} raised class="my-1 w-full" frameID="code-block" preview={() => body(true)} pinned={options()} buttons={
      <Popover open={options()} onOpenChange={options.set} align="end" size="small" offset={5}
        trigger={<IconButton opensPopup testID="code-block-options" label={t("result.codeOptions")} icon="preferences" selected={options()} />}>
        <View class="gap-3 px-3 py-2.5">
          <View class="flex-row items-center gap-5">
            <Txt grow>{t("files.wrap")}</Txt>
            <Switch testID="code-block-wrap" label={t("files.wrap")} checked={props.look.wrap()} onChange={props.look.wrap.set} />
          </View>
          <View class="flex-row items-center gap-5">
            <Txt grow>{t("result.lineNumbers")}</Txt>
            <Switch testID="code-block-numbers" label={t("result.lineNumbers")} checked={props.look.numbers()} onChange={props.look.numbers.set} />
          </View>
        </View>
      </Popover>
    }>
      {body()}
    </ResultFrame>
  );
}

type TableProps = Pick<TextViewProps, "classes" | "renderCustom" | "renderImage" | "onLinkPress"> & { table: TextViewTable };

export function TableActions(props: TableProps) {
  const document = (): TextViewDocument => ({ blocks: [{ type: "table", ...props.table }] });
  const title = computed(() => {
    const head = props.table.head.slice(0, 2);
    return resultTitle(t("result.table"), TextView.plainText({ blocks: [{ type: "table", head }] }));
  });
  const preview = () => (
    <TextView selectable document={document()} classes={{ ...props.classes,
      tableCell: "border-line-1 px-3 py-2 text-[16px] leading-6", tableHeaderCell: "text-[15px] font-medium text-fg-2",
    }} class="w-full"
      onLinkPress={props.onLinkPress} renderCustom={props.renderCustom} renderImage={props.renderImage} />
  );
  return (
    <ResultActions title={title()} format="table" testID="table-block"
      text={() => TextView.plainText(document())} preview={preview} />
  );
}
