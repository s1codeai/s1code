import { computed, keymap, signal, View, type InputRef, type JSX } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { t } from "nsh/i18n";
import { watch } from "../lib/reactive";
import { ContextMenu } from "./Menu";
import { Txt } from "./Txt";
import { Tip } from "./Tip";
import { control } from "./control";
import { fieldFocus, focusRing } from "./styles";

export function BrowserAddress(props: {
  url: string;
  file?: string;
  disabled: boolean;
  machine?: JSX.Element;
  items: JSX.Element;
  focus: (activate: () => void) => void;
  navigate: (url: string) => void;
}) {
  const draft = signal<string | null>(null);
  const focused = signal(false);
  const parts = computed(() => {
    if (props.file) {
      const slash = Math.max(props.file.lastIndexOf("/"), props.file.lastIndexOf("\\"));
      return { host: props.file.slice(slash + 1), path: props.file.slice(0, Math.max(slash, 0)) };
    }
    if (!props.url) return null;
    const url = new URL(props.url);
    const path = url.pathname === "/" && !url.search && !url.hash ? "" : url.pathname + url.search + url.hash;
    return { host: url.host, path };
  });
  let input: InputRef | undefined;
  const shown = () => props.file || props.url;
  const editing = () => draft() !== null || !shown();
  const activate = () => {
    if (props.disabled) return;
    const text = shown();
    draft.set(text);
    input?.focus();
    input?.setSelection(0, text.length);
  };
  props.focus(activate);
  const cancel = () => {
    input?.blur();
    draft.set(null);
  };
  const submit = (text: string) => {
    cancel();
    if (text.trim() && !props.disabled && text.trim() !== props.file) props.navigate(text.trim());
  };
  watch(focused, (editing) => {
    if (editing) return keymap.bind("escape", cancel, { when: "always", overFocused: true });
  });
  return (
    <View class="mx-1 min-w-0 flex-1 shrink flex-row items-center gap-1">
      {props.machine}
      <View class={`min-w-0 flex-1 flex-row items-center border border-transparent hover:bg-surface-1 ${control[28].height} ${control[28].corner}`}
        classList={{ "bg-surface-2": focused(), [fieldFocus]: editing() }}>
        <If when={editing()} else={
          <ContextMenu class="h-full min-w-0 flex-1" trigger={
            <View role="button" focusable testID="browser-location" class={`h-full w-full cursor-text flex-row items-center px-2 ${control[28].corner} ${focusRing}`}
              accessibilityLabel={shown()} tooltip={<Tip label={shown()} />} onPress={activate}>
              <Txt tone="2" shrink lines={1}>{parts()?.host ?? ""}</Txt>
              <If when={parts()?.path}>{(path) => <View class="min-w-0 shrink" classList={{ "ml-2": !!props.file }}><Txt tone="4" lines={1} middle={!!props.file}>{path()}</Txt></View>}</If>
            </View>
          }>{props.items}</ContextMenu>
        }>
          <BaseInput ref={(ref) => { input = ref; }} testID="browser-address" value={draft() ?? ""} placeholder={t("browser.address")}
            accessibilityLabel={t("browser.address")} autoFocus selectTextOnFocus autoCapitalize="none" autoComplete="off"
            autoCorrect={false} readonly={props.disabled} submitBehavior="submit"
            class="h-full min-w-0 flex-1 px-2 text-[13px] leading-[18px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25"
            onFocus={() => focused.set(true)}
            onChange={({ value }) => draft.set(value)} onSubmit={({ text }) => submit(text)}
            onBlur={() => { input = undefined; focused.set(false); draft.set(null); }} />
        </If>
      </View>
    </View>
  );
}
