import { View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { DiffCounts } from "../../shared/DiffCounts";
import type { PullRequestView, ThreadView } from "../../store/types";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { itemFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { LinkMenu, pullThing } from "../forge/LinkItems";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { pullRequestStatus } from "../workbench/pullRequestStatus";
import { pullStep } from "../workbench/pullStep";
import { hasPullStep, PullNext } from "./PostActions";
import { showProjectPull } from "./viewer";

export function PullRow(props: { project: ThreadView; chat: ThreadView; pr: PullRequestView }) {
  const step = pullStep({ get thread() { return props.chat; }, get pr() { return props.pr; } });
  const title = () => props.pr.title ?? t("pr.number", { number: props.pr.number });
  const open = () => showProjectPull(props.project, props.chat, props.pr);
  const row = () => (
    <View class={`w-full flex-row items-center gap-2.5 overflow-hidden px-3 py-2 ${itemFrame}`}>
      <View class="min-w-0 flex-1">
        <Pressable shape="media" label={title()} testID={`feed-pr-${props.pr.number}`} onPress={open}>
          <View class="flex-row items-center gap-2.5">
            <Icon name={pullRequestIcon(props.pr)} tone={pullRequestTone(props.pr)} />
            <View class="min-w-0 flex-1">
              <Txt lines={1}>{title()}</Txt>
              <View class="min-w-0 flex-row items-center gap-1.5">
                <Txt size="small" tone="3" lines={1} shrink>{joinDots([t("pr.number", { number: props.pr.number }), pullRequestStatus(props.pr)])}</Txt>
                <If when={props.pr.additions != null && props.pr.deletions != null}><DiffCounts added={props.pr.additions ?? 0} removed={props.pr.deletions ?? 0} small /></If>
              </View>
            </View>
          </View>
        </Pressable>
      </View>
      <If when={hasPullStep(step)}><ControlRow height={24} spacing="mixed"><PullNext step={step} framed /></ControlRow></If>
    </View>
  );
  return <LinkMenu thing={pullThing(props.pr)} thread={props.chat} open={open} trigger={row()} />;
}
