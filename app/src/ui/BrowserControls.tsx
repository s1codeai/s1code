import { computed, keymap, signal, View, type InputRef } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { t } from "nsh/i18n";
import { watch } from "../lib/reactive";
import { Txt } from "./Txt";
import { Icon } from "./Icon";
import { Tip } from "./Tip";
import { fieldFocus, focusRing } from "./styles";

export function BrowserAddress(props: {
  url: string;
  disabled: boolean;
  remote?: string;
  focus: (activate: () => void) => void;
  navigate: (url: string) => void;
}) {
  const draft = signal<string | null>(null);
  const focused = signal(false);
  const parts = computed(() => {
    if (!props.url) return null;
    const url = new URL(props.url);
    const path = url.pathname === "/" && !url.search && !url.hash ? "" : url.pathname + url.search + url.hash;
    return { host: url.host, path };
  });
  let input: InputRef | undefined;
  const editing = () => draft() !== null || !props.url;
  const activate = () => {
    if (props.disabled) return;
    const text = props.url;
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
    if (text.trim() && !props.disabled) props.navigate(text.trim());
  };
  watch(focused, (editing) => {
    if (editing) return keymap.bind("escape", cancel, { when: "always", overFocused: true });
  });
  return (
    <View class="min-w-0 flex-1 shrink flex-row items-center gap-1">
      <If when={props.remote}>
        {(name) => (
          <View class="max-w-[84px] shrink flex-row items-center gap-1" tooltip={<Tip label={name()} />}>
            <Icon name="cloud" size={14} tone="3" /><Txt lines={1} shrink size="small" tone="3">{name()}</Txt>
          </View>
        )}
      </If>
      <View class="h-7 min-w-0 flex-1 flex-row items-center rounded-(--radius-row) border border-transparent hover:bg-surface-1"
        classList={{ "bg-surface-2": focused(), [fieldFocus]: editing() }}>
        <If when={editing()} else={
          <View role="button" focusable testID="browser-location" class={`h-full min-w-0 flex-1 cursor-text flex-row items-center rounded-(--radius-row) px-2 ${focusRing}`}
            accessibilityLabel={props.url} tooltip={<Tip label={props.url} />} onPress={activate}>
            <Txt tone="2" shrink lines={1}>{parts()?.host ?? ""}</Txt>
            <If when={parts()?.path}>{(path) => <Txt tone="4" lines={1} shrink>{path()}</Txt>}</If>
          </View>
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
