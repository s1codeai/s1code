import { computed, keymap, signal, View, type InputRef, type ViewRef } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { t } from "nsh/i18n";
import { pending } from "../lib/timers";
import { watch } from "../lib/reactive";
import { Txt } from "./Txt";
import { Icon } from "./Icon";
import { Tip } from "./Tip";

export function BrowserAddress(props: {
  url: string;
  submitted?: string;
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
  const activate = () => {
    if (props.disabled) return;
    const text = props.submitted ?? props.url;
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
      <View class="h-7 min-w-0 flex-1 flex-row items-center rounded-(--radius-row) hover:bg-surface-1"
        classList={{ "bg-surface-2 ring-1 ring-focus": focused() }}>
        <If when={draft() !== null || !!props.submitted || !props.url} else={
          <View role="button" focusable testID="browser-location" class="h-full min-w-0 flex-1 cursor-text flex-row items-center px-2"
            accessibilityLabel={props.url} tooltip={<Tip label={props.url} />} onPress={activate}>
            <Txt tone="2" shrink lines={1}>{parts()?.host ?? ""}</Txt>
            <If when={parts()?.path}>{(path) => <Txt tone="4" lines={1} shrink>{path()}</Txt>}</If>
          </View>
        }>
          <BaseInput ref={(ref) => { input = ref; }} testID="browser-address" value={draft() ?? props.submitted ?? ""} placeholder={t("browser.address")}
            accessibilityLabel={t("browser.address")} autoFocus={!props.submitted} selectTextOnFocus autoCapitalize="none" autoComplete="off"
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

const inputMarkers = ["\u200b", "\u2060"] as const;

export function BrowserKeyboard(props: {
  inputRef: (input: ViewRef) => void;
  text: (value: string) => void;
  press: (name: string, mask: number) => void;
  copy: (cut: boolean) => void;
}) {
  const buffer = signal<string>(inputMarkers[0]);
  const focused = signal(false);
  const clear = pending();
  let composing = false;
  let sent = { marker: "", length: 0 };
  const reset = () => buffer.set(sent.marker === inputMarkers[0] ? inputMarkers[1] : inputMarkers[0]);
  const forward = (value: string, allowDelete: boolean) => {
    const marker = inputMarkers.find((prefix) => value.startsWith(prefix)) ?? "";
    const start = marker === sent.marker ? sent.length : marker.length;
    if (value.length > start) props.text(value.slice(start));
    else if (allowDelete && (!value || value.length < start)) props.press("Backspace", 0);
    sent = { marker, length: value.length };
    clear.frame(reset);
  };
  const blur = () => {
    focused.set(false);
    clear.cancel();
    composing = false;
    reset();
  };
  watch(focused, (active) => {
    if (!active) return;
    const bindings: Record<string, () => void> = {};
    for (const key of ["Tab", "Enter", "Escape", "Backspace", "Delete", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End"]) {
      const stroke = key.toLowerCase().replace(/^arrow/, "");
      bindings[stroke] = () => props.press(key, 0);
      bindings[`shift+${stroke}`] = () => props.press(key, 8);
    }
    bindings["mod+a"] = () => props.press("a", 2);
    bindings["mod+z"] = () => props.press("z", 2);
    bindings["mod+shift+z"] = () => props.press("z", 10);
    bindings["mod+c"] = () => props.copy(false);
    bindings["mod+x"] = () => props.copy(true);
    return keymap.bind(bindings, { when: "always", repeat: true, forFocus: true });
  });
  return (
    <BaseInput ref={props.inputRef} testID="browser-keyboard" accessibilityLabel={t("browser.keyboard")}
      class="absolute left-0 top-0 size-1 opacity-0" caret={false} value={buffer()} autoComplete="off"
      autoCorrect={false} autoCapitalize="none" submitBehavior="submit" onFocus={() => focused.set(true)}
      onBlur={blur}
      onCompositionChange={(event) => {
        if (composing === event.composing) return;
        composing = event.composing;
        if (composing) clear.cancel();
        else forward(buffer(), false);
      }}
      onChange={({ value }) => {
        buffer.set(value);
        if (!composing) forward(value, true);
      }}
      onSubmit={() => props.press("Enter", 0)} />
  );
}
