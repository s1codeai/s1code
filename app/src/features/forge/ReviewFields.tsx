import { resource, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { FailureCode, ForgeReactionView, SetReactionView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";
import { TextField } from "../../ui/TextField";
import { Menu, MenuItem, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { ForgePopup } from "./ForgePopup";

export function ReviewEdit(props: {
  label: string; value: string; allowed: boolean; testID: string; multiline?: boolean; children: JSX.Element;
  save: (value: string) => Promise<boolean>;
}) {
  const draft = signal<string | null>(null);
  const submit = task(async () => {
    const value = draft();
    if (!props.allowed || value === null || (!props.multiline && !value.trim())) return;
    if (value === props.value || await props.save(value)) draft.set(null);
  });
  return <If when={draft() !== null} else={
    <View class={props.multiline ? "gap-1" : "min-w-0 flex-row items-center gap-1"}>
      <If when={props.multiline}>
        <View class="flex-row items-center gap-1">
          <Txt size="small" tone="3" weight="medium">{props.label}</Txt>
          <If when={props.allowed}><Button size="small" icon="rename" label="" accessibilityLabel={props.label}
            testID={`${props.testID}-edit`} onPress={() => draft.set(props.value)} /></If>
        </View>
      </If>
      {props.children}
      <If when={!props.multiline && props.allowed}><Button size="small" icon="rename" label="" accessibilityLabel={props.label}
        testID={`${props.testID}-edit`} onPress={() => draft.set(props.value)} /></If>
    </View>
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

export type Candidate = { value: string; detail?: string };
type CandidateLoad = { values: Candidate[]; error?: FailureCode | null };
export type LoadCandidates = (query: string) => Promise<CandidateLoad>;

function CandidateChoices(props: {
  people?: boolean; label: string; load: LoadCandidates; picked: string[]; busy?: boolean; limit?: number; single?: boolean;
  onChange: (value: string[]) => void;
}) {
  const text = signal("");
  const query = signal("");
  const debounce = pending();
  const loading = () => props.people ? t("review.loadingPeople") : t("review.loadingLabels");
  const choices = resource(query, (value) => props.load(value));
  const options = () => {
    const needle = query().toLowerCase();
    const rows = (choices()?.values ?? []).filter((row) => row.value.toLowerCase().includes(needle) || row.detail?.toLowerCase().includes(needle));
    const found = new Set(rows.map((row) => row.value));
    const selected = props.picked.filter((value) => !found.has(value) && value.toLowerCase().includes(query().toLowerCase()));
    return [...selected.map((value): Candidate => ({ value })), ...rows];
  };
  return <View class="w-[240px] gap-1 p-2">
    <Input value={text()} placeholder={t("review.findCandidates", { label: props.label })} onChange={(value) => {
      text.set(value);
      debounce.after(250, () => query.set(value.trim()));
    }} />
    <Scroll class="max-h-52" contentClass="gap-0.5">
      <If when={props.single}><Button size="small" label={t("forge.any")} selected={!props.picked.length}
        onPress={() => props.onChange([])} /></If>
      <Each of={options()} key={(row) => row.value}>
        {(row) => {
          const chosen = () => props.picked.includes(row().value);
          return <Button size="small" label={row().value} selected={chosen()} icon={chosen() ? "check" : undefined}
            disabled={props.busy || (!chosen() && !props.single && props.picked.length >= (props.limit ?? Infinity))}
            onPress={() => {
              const item = row().value;
              if (props.single) props.onChange([item]);
              else props.onChange(chosen() ? props.picked.filter((value) => value !== item) : [...props.picked, item]);
            }} />;
        }}
      </Each>
      <If when={choices.error() || choices()?.error}>
        <Button size="small" label={t("forge.retry")} onPress={() => choices.refetch()} />
      </If>
      <If when={choices.loading() || (!choices.error() && !choices()?.error && !options().length)}>
        <Txt tone="3" size="small">{choices.loading() ? loading() : t("review.noCandidates")}</Txt>
      </If>
    </Scroll>
  </View>;
}

export function ReviewPicker(props: {
  label: string; values: string[]; allowed: boolean; testID: string; load: LoadCandidates; limit?: number;
  single?: boolean; filter?: boolean; people?: boolean;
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
    icon="plus" iconOnly={!props.filter} testID={props.testID} open={open()} onOpenChange={setOpen}>
    <If when={open()}>
      <CandidateChoices people={props.people} label={props.label} load={props.load} picked={shown()} limit={props.limit} single={props.single}
        onChange={(values) => {
          const next = working();
          if (next) working.set({ ...next, values });
          if (props.single) setOpen(false);
        }} />
    </If>
  </ForgePopup>;
  return <If when={!props.filter} else={picker()}>
    <View class="min-w-0 flex-row flex-wrap items-center gap-1">
      <Txt size="small" tone="3">{props.label}</Txt>
      <Each of={shown()} key={(value) => value}>
        {(value) => <View class="rounded-full bg-surface-2 px-2 py-0.5"><Txt tone="2" size="small">{value()}</Txt></View>}
      </Each>
      <If when={props.allowed}>{picker()}</If>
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
  const change = task(async (content: SetReactionView["content"]) => {
    if (props.allowed) await props.save(content, !props.values.find((reaction) => reaction.content === content)?.viewerHasReacted);
  });
  return <View class="flex-row flex-wrap items-center gap-1">
    <Each of={props.values} key={(reaction) => reaction.content}>
      {(reaction) => <Button size="small" variant="outline" selected={reaction().viewerHasReacted} disabled={!props.allowed || change.busy()}
        label={`${reactions[reaction().content].icon} ${reaction().count}`}
        accessibilityLabel={reactions[reaction().content].label()} onPress={() => void change(reaction().content)} />}
    </Each>
    <If when={props.allowed}>
      <Menu label={t("review.addReaction")} trigger={<MenuTrigger variant="inline" icon="plus" label={t("review.addReaction")} />}
        width="narrow" align="end">
        <Each of={reactionKinds} key={(value) => value}>
          {(value) => <MenuItem label={`${reactions[value()].icon} ${reactions[value()].label()}`} checkable
            checked={props.values.some((reaction) => reaction.content === value() && reaction.viewerHasReacted)}
            disabled={change.busy()} onSelect={() => void change(value())} />}
        </Each>
      </Menu>
    </If>
  </View>;
}

export function ReviewInput(props: {
  value: string; label: string; testID: string; disabled?: boolean; onEdit: (value: string) => void; submit?: () => void;
}) {
  return <View class="min-w-0 rounded-lg border border-line-2 bg-raised px-2 py-1">
    <Input value={props.value} placeholder={props.label} disabled={props.disabled} variant="box" testID={props.testID}
      onChange={props.onEdit} onShortcutSubmit={props.submit} />
  </View>;
}
