import { View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { LabelColorView } from "../../store/types";
import { control, corner } from "../../ui/control";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { MicroButton } from "../../ui/IconButton";
import { Chevron, Pop, Reveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Skeleton, SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { cardFrame, cardRow, cardRowFlush } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { CandidatePicker, LabelDot, usePicking, type LoadCandidates } from "./ReviewFields";

const rowClass = (bare: boolean) => `${cardRow} ${bare ? cardRowFlush : ""}`;

export function CardRow(props: {
  lead: JSX.Element; label: string; prefix?: string; quiet?: boolean; note?: string; open?: boolean; leads?: boolean; onPress?: () => void; tail?: JSX.Element; children?: JSX.Element;
  first?: boolean; bare: boolean; testID: string; rowRef?: (view: ViewRef) => void;
}) {
  return (
    <View testID={props.testID} ref={props.rowRef}>
      <If when={!props.first}><View class="h-px bg-line-1" classList={{ "mx-3": !props.bare }} /></If>
      <ControlRow height={24} fit="grow" class={`group ${rowClass(props.bare)}`}>
        <Pressable shape={props.onPress ? "cardFill" : "cardText"} label={props.label} expanded={props.open} disabled={!props.onPress} keepDisabledOpacity
          testID={`${props.testID}-toggle`} onPress={() => props.onPress?.()}>
          <View class="min-w-0 flex-1 flex-row items-center gap-3">
            <View class="size-4 shrink-0 items-center justify-center">{props.lead}</View>
            <View class="min-w-0 shrink flex-row items-center gap-1.5">
              <If when={props.prefix}><Txt tone="3" tabular>{props.prefix}</Txt></If>
              <Txt tone={props.quiet ? "3" : "1"} lines={1} shrink>{props.label}</Txt>
              <Txt size="small" tone="3" lines={1} tabular>{props.note}</Txt>
              <If when={props.open !== undefined || props.leads}>
                <View class="opacity-0 group-hover:opacity-100 group-focus-within:opacity-100" classList={{ "opacity-100": props.open === true }}>
                  <Chevron open={props.open === true} size={12} />
                </View>
              </If>
            </View>
          </View>
        </Pressable>
        <If when={props.tail}><View class="shrink-0 flex-row items-center gap-1 pr-1">{props.tail}</View></If>
      </ControlRow>
      <If when={props.open !== undefined}>
        <Reveal open={props.open === true} animate class={props.bare ? "-mx-2" : ""} content={
          <View class="pb-2" classList={{ "pl-10 pr-2": !props.bare, "px-2": props.bare }}>{props.children}</View>
        } />
      </If>
    </View>
  );
}

export function CardPanel(props: { bare: boolean; testID: string; children: JSX.Element }) {
  return <View testID={props.testID} classList={{ [cardFrame]: !props.bare }}>{props.children}</View>;
}

export function CardSkeleton(props: { bare: boolean }) {
  return (
    <CardPanel testID="detail-card-loading" bare={props.bare}>
      <Skeleton>
        <Each of={["w-24", "w-32", "w-18"]} key={(width) => width}>
          {(width, index) => (
            <>
              <If when={index() > 0}><View class="h-px bg-line-1" classList={{ "mx-3": !props.bare }} /></If>
              <View class={rowClass(props.bare)}>
                <View class="flex-row items-center gap-3 px-2"><SkeletonIcon /><SkeletonBar class={`h-2 ${width()}`} fill="soft" /></View>
              </View>
            </>
          )}
        </Each>
      </Skeleton>
    </CardPanel>
  );
}

export function LabelsRow(props: {
  labels: string[]; colors: LabelColorView[]; allowed: boolean; testID: string; open: boolean; bare: boolean; toggle: () => void;
  load: LoadCandidates; save: (values: string[], before: string[]) => Promise<boolean>;
}) {
  const picking = usePicking({
    get values() { return props.labels; }, get allowed() { return props.allowed; }, save: (values, before) => props.save(values, before),
  });
  const color = (name: string) => props.colors.find((label) => label.name === name)?.color;
  const press = () => {
    if (props.labels.length) return props.toggle;
    return props.allowed ? () => picking.setOpen(true) : undefined;
  };
  const empty = () => props.allowed ? t("pr.addLabels") : t("pr.noLabels");
  return (
    <CardRow testID={`${props.testID}-row`} bare={props.bare} label={props.labels.length ? tn("pr.labelCount", props.labels.length) : empty()}
      quiet={!props.labels.length}
      lead={<Icon name="tag" size={16} tone="3" />} open={props.labels.length ? props.open : undefined} onPress={press()}
      tail={<If when={props.allowed}>
        <CandidatePicker label={t("pr.addLabels")} subject={t("issue.labels")} testID={props.testID} picking={picking} load={props.load} />
      </If>}>
      <View class="flex-row flex-wrap gap-1.5">
        <Each of={props.labels} key={(name) => name}>
          {(name) => <Pop class={`group min-w-0 max-w-full flex-row items-center gap-1.5 bg-surface-2 pl-2.5 pr-0.5 ${control[24].height} ${corner.round}`}>
            <LabelDot color={color(name())} />
            <Txt size="small" tone="2" lines={1} shrink>{name()}</Txt>
            <If when={props.allowed} else={<View class="w-2" />}>
              <MicroButton round icon="close" label={t("pr.removeLabel", { name: name() })}
                onPress={() => void props.save(props.labels.filter((label) => label !== name()), props.labels)} />
            </If>
          </Pop>}
        </Each>
      </View>
    </CardRow>
  );
}
