import { resource, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { FailureCode, ForgeLabelView, ForgeReactionView, LabelColorView, SetReactionView } from "../../store/types";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Icon } from "../../ui/Icon";
import { Popover } from "../../ui/Popover";
import type { IconName } from "../../ui/icons";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";
import { TextField } from "../../ui/TextField";

import { Txt } from "../../ui/Txt";
import { ForgePopup } from "./ForgePopup";
import { reviewEditorDraft } from "./reviewDrafts";
import { ReviewSection } from "./ReviewSection";
import { scrollbarTheme } from "../../ui/scrollbar";
import { fieldFocus } from "../../ui/styles";

export function ReviewEdit(props: {
  label: string; value: string; allowed: boolean; testID: string; multiline?: boolean; section?: { open: boolean; toggle: () => void }; children: JSX.Element;
  save: (value: string) => Promise<boolean>;
  scope?: string; hoverEdit?: boolean;
}) {
  const draft = props.scope ? reviewEditorDraft(() => props.scope ?? "", () => props.testID) : signal<string | null>(null);
  const submit = task(async () => {
    const value = draft();
    if (!props.allowed || value === null || (!props.multiline && !value.trim())) return;
    if (value === props.value || await props.save(value)) draft.set(null);
  });
  const edit = () => <If when={props.allowed}>
    <View classList={{ "opacity-0 group-hover:opacity-100 focus-within:opacity-100": props.hoverEdit === true }}>
      <Button size="small" icon="rename" label="" accessibilityLabel={props.label}
        testID={`${props.testID}-edit`} onPress={() => draft.set(props.value)} />
    </View>
  </If>;
  return <If when={draft() !== null && (!props.scope || !submit.busy())} else={
    <If when={props.section} else={
      <View class={props.multiline ? "gap-1" : "group min-h-6 min-w-0 flex-row items-center gap-1"}>
        <If when={props.multiline}>
          <View class="flex-row items-center gap-1">
            <Txt size="small" tone="3" weight="medium">{props.label}</Txt>
            {edit()}
          </View>
        </If>
        <View class={props.multiline ? "min-w-0" : "min-w-0 flex-1 flex-row"}
          tooltip={!props.multiline && props.value ? <Tip label={props.value} maxWidth={440} /> : undefined}>{props.children}</View>
        <If when={!props.multiline}>{edit()}</If>
      </View>
    }>
      {(section) => <ReviewSection label={props.label} open={section().open} toggle={section().toggle} actions={edit()}>
        {props.children}
      </ReviewSection>}
    </If>
  }>
    <View class="gap-1">
      <TextField label={props.label} placeholder={props.label} value={draft() ?? ""} width="full" multiline={props.multiline}
        autoFocus disabled={submit.busy()} onEdit={draft.set} onCommit={() => void submit()} submitOnly testID={props.testID} />
      <View class="flex-row justify-end gap-1">
        <Button size="small" label={t("common.cancel")} disabled={submit.busy()} onPress={() => draft.set(null)} />
        <Button size="small" label={t("review.save")} variant="solid" busy={submit.busy()}
          disabled={!props.allowed || submit.busy() || (!props.multiline && !draft()?.trim())}
          testID={`${props.testID}-save`} onPress={() => void submit()} />
      </View>
    </View>
  </If>;
}

export function LabelDot(props: { color?: string | null }) {
  return <If when={props.color && /^[0-9a-f]{6}$/i.test(props.color)}>
    <View class="size-2 shrink-0 rounded-full border border-line-1" style={{ backgroundColor: `#${props.color}` }} testID="forge-label-color" />
  </If>;
}

export type Candidate = { value: string; detail?: string; labelColor?: string | null; count?: number };
export const labelCandidate = (label: ForgeLabelView): Candidate => ({
  value: label.name, labelColor: label.color, detail: label.description ?? undefined,
});
type CandidateLoad = { values: Candidate[]; error?: FailureCode | null };
export type LoadCandidates = (query: string) => Promise<CandidateLoad>;

function CandidateChoices(props: {
  label: string; load: LoadCandidates; picked: string[]; busy?: boolean; limit?: number; single?: boolean; empty?: string; loading?: string;
  onChange: (value: string[]) => void;
}) {
  const text = signal("");
  const query = signal("");
  const debounce = pending();
  const choices = resource(query, (value) => props.load(value));
  const options = () => {
    const needle = query().toLowerCase();
    const rows = (choices()?.values ?? []).filter((row) => row.value.toLowerCase().includes(needle) || row.detail?.toLowerCase().includes(needle));
    const found = new Set(rows.map((row) => row.value));
    const selected = props.picked.filter((value) => !found.has(value) && value.toLowerCase().includes(query().toLowerCase()));
    return [...selected.map((value): Candidate => ({ value })), ...rows];
  };
  const emptyLabel = () => {
    if (choices.loading()) return props.loading ?? t("review.loadingLabels");
    if (query()) return t("review.noCandidates");
    return props.empty ?? t("review.noCandidates");
  };
  return <View class="gap-1 p-2">
    <Input value={text()} placeholder={t("review.findCandidates", { label: props.label })} onChange={(value) => {
      text.set(value);
      debounce.after(250, () => query.set(value.trim()));
    }} />
    <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-52" contentClass="gap-0.5">
      <If when={props.single}><Button size="small" label={t("forge.any")} selected={!props.picked.length}
        onPress={() => props.onChange([])} /></If>
      <Each of={options()} key={(row) => row.value}>
        {(row) => {
          const chosen = () => props.picked.includes(row().value);
          return <Pressable shape="row" label={[row().value, row().detail].filter(Boolean).join(" · ")}
            selected={chosen()} disabled={props.busy || (!chosen() && !props.single && props.picked.length >= (props.limit ?? Infinity))}
            onPress={() => {
              const item = row().value;
              if (props.single) props.onChange([item]);
              else props.onChange(chosen() ? props.picked.filter((value) => value !== item) : [...props.picked, item]);
            }}>
            <View class="min-w-0 min-h-7 flex-row items-center gap-1 px-1.5">
              <LabelDot color={row().labelColor} />
              <View class="min-w-0 flex-1 gap-0.5">
                <Txt size="small" lines={1}>{row().value}</Txt>
                <If when={row().detail}><Txt size="kbd" tone="3" lines={1}>{row().detail}</Txt></If>
              </View>
              <If when={chosen()}><Icon name="check" size={12} tone="2" /></If>
            </View>
          </Pressable>;
        }}
      </Each>
      <If when={choices.error() || choices()?.error}>
        <Button size="small" label={t("forge.retry")} onPress={() => choices.refetch()} />
      </If>
      <If when={choices.loading() || (!choices.error() && !choices()?.error && !options().length)}>
        <Txt tone="3" size="small">{emptyLabel()}</Txt>
      </If>
    </Scroll>
  </View>;
}

export function ReviewPicker(props: {
  label: string; values: string[]; allowed: boolean; testID: string; load: LoadCandidates; limit?: number;
  single?: boolean; filter?: boolean; aligned?: boolean; previous?: string[]; detail?: (value: string) => string | undefined; colors?: LabelColorView[]; icon?: IconName; empty?: string; loading?: string;
  save: (values: string[], baseline: string[]) => Promise<boolean>;
}) {
  const open = signal(false);
  const working = signal<{ values: string[]; baseline: string[] } | null>(null);
  const shown = () => working()?.values ?? props.values;
  const save = task(async (next: { values: string[]; baseline: string[] }) => {
    try {
      if (props.allowed && (next.values.length !== next.baseline.length || next.values.some((value) => !next.baseline.includes(value)))) {
        await props.save(next.values, next.baseline);
      }
    } finally {
      working.set(null);
    }
  });
  const setOpen = (value: boolean) => {
    if (value && (!props.allowed || save.busy())) return;
    open.set(value);
    if (value) working.set({ values: props.values.slice(), baseline: props.values.slice() });
    else {
      const next = working();
      if (next && !save.busy()) void save(next);
    }
  };
  const picker = () => <ForgePopup label={props.filter ? shown().join(", ") || t("forge.any") : props.label}
    icon="plus" iconOnly={!props.filter} size="small" testID={props.testID} open={open()} onOpenChange={setOpen}>
    <If when={open()}>
      <CandidateChoices label={props.label} load={props.load} picked={shown()} limit={props.limit} single={props.single} empty={props.empty} loading={props.loading}
        onChange={(values) => {
          const next = working();
          if (next) working.set({ ...next, values });
          if (props.single) setOpen(false);
        }} />
    </If>
  </ForgePopup>;
  return <If when={!props.filter} else={picker()}>
    <View class="min-h-7 min-w-0 flex-row items-center">
      <View class="shrink-0 flex-row items-center gap-1" classList={{ "w-[76px]": props.aligned === true, "pr-1": !props.aligned }}>
        <If when={props.icon}>{(icon) => <Icon name={icon()} size={14} tone="3" />}</If>
        <Txt size="small" tone="3">{props.label}</Txt>
      </View>
      <View class="min-w-0 flex-1 flex-row flex-wrap items-center gap-1">
      <Each of={[...new Set([...shown(), ...(props.previous ?? [])])]} key={(value) => value}>
        {(value) => <View class="min-w-0 shrink flex-row items-center gap-1 rounded-full bg-surface-2 px-2 py-0.5">
          <LabelDot color={props.colors?.find((item) => item.name === value())?.color} />
          <Txt tone="2" size="small" lines={1} shrink>{value()}</Txt>
          <If when={props.detail?.(value())}>{(detail) => <Txt size="small" tone="3">{detail()}</Txt>}</If>
        </View>}
      </Each>
      <If when={props.allowed} else={<If when={!shown().length}><Txt size="small" tone="3">{props.empty ?? t("forge.noPickerPermission")}</Txt></If>}>{picker()}</If>
      </View>
    </View>
  </If>;
}

const reactions: Record<SetReactionView["content"], { icon: string; label: () => string }> = {
  thumbsUp: { icon: "👍", label: () => t("review.thumbsUp") },
  thumbsDown: { icon: "👎", label: () => t("review.thumbsDown") },
  laugh: { icon: "😄", label: () => t("review.laugh") },
  hooray: { icon: "🎉", label: () => t("review.hooray") },
  confused: { icon: "😕", label: () => t("review.confused") },
  heart: { icon: "❤️", label: () => t("review.heart") },
  rocket: { icon: "🚀", label: () => t("review.rocket") },
  eyes: { icon: "👀", label: () => t("review.eyes") },
};
const reactionKinds = Object.keys(reactions) as (keyof typeof reactions)[];

export function ReviewReactions(props: {
  values: ForgeReactionView[]; allowed: boolean; save: (content: SetReactionView["content"], reacted: boolean) => Promise<boolean>;
}) {
  const open = signal(false);
  const change = task(async (content: SetReactionView["content"]) => {
    if (props.allowed) await props.save(content, !props.values.find((reaction) => reaction.content === content)?.viewerHasReacted);
  });
  return <View class="flex-row flex-wrap items-center gap-1"
    classList={{ "absolute right-2 top-1.5 opacity-0 group-hover:opacity-100 focus-within:opacity-100": !props.values.length }}>
    <Each of={props.values} key={(reaction) => reaction.content}>
      {(reaction) => <Button size="small" variant="outline" selected={reaction().viewerHasReacted} disabled={!props.allowed || change.busy()}
        label={`${reactions[reaction().content].icon} ${reaction().count}`}
        accessibilityLabel={reactions[reaction().content].label()} onPress={() => void change(reaction().content)} />}
    </Each>
    <If when={props.allowed}>
      <Popover open={open()} onOpenChange={open.set} align="end" placement="top"
        trigger={<Button opensPopup size="small" label="" accessibilityLabel={t("review.addReaction")} icon="plus" />}>
        <View class="flex-row items-center gap-0.5 p-1" testID="review-reaction-picker">
          <Each of={reactionKinds} key={(value) => value}>
            {(value) => <Pressable shape="emote" label={reactions[value()].label()} tooltip={<Tip label={reactions[value()].label()} />}
              selected={props.values.some((reaction) => reaction.content === value() && reaction.viewerHasReacted)}
              disabled={change.busy()} onPress={() => { open.set(false); void change(value()); }}>
              <Txt>{reactions[value()].icon}</Txt>
            </Pressable>}
          </Each>
        </View>
      </Popover>
    </If>
  </View>;
}

export function ReviewInput(props: {
  value: string; label: string; testID: string; disabled?: boolean; bare?: boolean; onEdit: (value: string) => void; submit?: () => void;
}) {
  return <View class="min-w-0" classList={{ [`rounded-(--radius-box) border border-line-2 bg-raised px-2 py-1 ${fieldFocus}`]: !props.bare }}>
    <Input value={props.value} placeholder={props.label} disabled={props.disabled} variant="box" testID={props.testID}
      onChange={props.onEdit} onShortcutSubmit={props.submit} />
  </View>;
}
