import { cleanup, Image, Scroll, signal, View, windowSize } from "nsh";
import { t } from "nsh/i18n";
import { AnnotationCount } from "../../../ui/Annotation";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { isNarrow } from "../../../ui/layout";
import { Popover } from "../../../ui/Popover";
import { Pressable } from "../../../ui/Pressable";
import { Txt } from "../../../ui/Txt";
import type { Notes } from "./picking";
import { changeDraft } from "./state";
import { scrollbarTheme } from "../../../ui/scrollbar";

function Preview(props: { png: Uint8Array }) {
  const source = URL.createObjectURL(new Blob([props.png], { type: "image/png" }));
  cleanup(() => URL.revokeObjectURL(source));
  return (
    <View class="h-[18px] w-[26px] shrink-0 overflow-hidden rounded-(--radius-glyph) border border-line-2 bg-surface-1">
      <Image testID="browser-note-thumbnail" src={source} class="h-full w-full" style={{ objectFit: "contain" }} />
    </View>
  );
}

function EditList(props: { notes: Notes; close: () => void }) {
  const { notes } = props;
  const rows = () => notes.draft().pending;
  const summary = () => rows().length === 1 ? t("browser.oneEdit") : t("browser.edits", { count: rows().length });
  const clear = () => {
    props.close();
    changeDraft(notes.id, { pending: [] });
  };
  return (
    <View testID="browser-edit-list" class="gap-1 bg-pick-panel p-1.5" style={{ width: Math.min(280, windowSize().width - 32) }}>
      <View class="h-6 flex-row items-center pl-1.5">
        <Txt size="nav" tone="2" grow>{summary()}</Txt>
        <Button label={t("browser.clear")} size="small" testID="browser-notes-clear" onPress={clear} />
      </View>
      <Scroll scrollbar={scrollbarTheme} smoothWheel style={{ maxHeight: Math.min(290, windowSize().height * 0.48) }}>
        <Each of={rows()} key={(note) => note}>
          {(note, i) => (
            <View class="group flex-row items-center gap-1 rounded-(--radius-compact) pl-1.5 pr-0.5 hover:bg-surface-2"
              classList={{ "h-7": !isNarrow(), "h-11": isNarrow() }}
              onMouseEnter={() => notes.highlighted.set(i())} onMouseLeave={() => notes.highlighted.set(undefined)}>
              <Pressable shape="fill" label={note().text} testID={`browser-edit-${i() + 1}`} onPress={() => {
                props.close();
                notes.revise(i());
              }}>
                <View class="h-4 min-w-4 shrink-0 items-center justify-center rounded-(--radius-glyph) bg-pick-action px-0.5">
                  <Txt tone="on-material" weight="medium" size="kbd" tabular>{i() + 1}</Txt>
                </View>
                <If when={note().marks[0]?.hit.png}>{(png) => <Preview png={png()} />}</If>
                <Txt size="nav" lines={1} grow>{note().text.replace(/\s+/g, " ").trim()}</Txt>
              </Pressable>
              <View classList={{ "opacity-0 group-hover:opacity-100 focus-within:opacity-100": !isNarrow() }}>
                <IconButton label={t("browser.deleteNote", { number: String(i() + 1) })} size={20} iconSize={14} icon="close"
                  testID={`browser-remove-${i() + 1}`} onPress={() => {
                    if (rows().length === 1) props.close();
                    notes.remove(i());
                  }} />
              </View>
            </View>
          )}
        </Each>
      </Scroll>
      <If when={!notes.active()}>
        <Button label={t("browser.moreNotes")} icon="plus" size="small" testID="browser-add-more" onPress={() => {
          props.close();
          notes.toggle();
        }} />
      </If>
    </View>
  );
}

export function BatchEdits(props: { notes: Notes; disabled: boolean }) {
  const { notes } = props;
  const open = signal(false);
  const items = () => notes.draft().pending;
  const change = (next: boolean) => {
    open.set(next);
    if (!next) notes.highlighted.set(undefined);
  };
  return (
    <View class="h-6 shrink-0 flex-row items-center rounded-full bg-pick-action">
      <Pressable shape="inline" disabled={props.disabled} label={items().length === 1 ? t("browser.send") : t("browser.sendAll", { count: items().length })}
        testID="browser-send-all" onPress={() => notes.send(items())}>
        <View class="h-6 flex-row items-center gap-1 rounded-l-full pl-1 pr-2.5 hover:bg-on-material/10 active:bg-scrim">
          <AnnotationCount count={items().length} />
          <Txt size="nav" weight="medium" tone="on-material">{t("browser.sendShort")}</Txt>
        </View>
      </Pressable>
      <View class="h-5 w-px bg-scrim" />
      <Popover open={open()} onOpenChange={change} placement="bottom" align="end" offset={9}
        trigger={<IconButton label={t("browser.viewNotes")} tone="on-material" size={24} icon="chevron-down" iconSize={14}
          testID="browser-pending" selected={open()} disabled={props.disabled} />}>
        <EditList notes={notes} close={() => change(false)} />
      </Popover>
    </View>
  );
}
