import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { IssueDetailView, IssuePullRequestView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { CardPanel, CardRow, LabelsRow } from "./DetailCard";
import type { IssueWrites } from "./IssueWrites";
import { CandidatePicker, usePicking } from "./ReviewFields";
import { pullRequestFromUrl } from "./targets";

export type IssueCardSection = "assignees" | "pullRequests" | "labels";
type CardProps = {
  detail: IssueDetailView; writes: IssueWrites; bare: boolean; open: (section: IssueCardSection) => boolean; toggle: (section: IssueCardSection) => void;
  onPullRequest: (pr: IssuePullRequestView) => void;
};

const same = (a: string, b?: string) => a.toLowerCase() === b?.toLowerCase();

function AssigneesRow(props: CardProps) {
  const { writes } = props;
  const people = () => props.detail.assignees;
  const allowed = () => writes.can("canAssign");
  const save = (assignees: string[]) => writes.update({ assignees });
  const picking = usePicking({ get values() { return people(); }, get allowed() { return allowed(); }, save });
  const several = () => people().length > 1;
  const label = () => {
    const [first] = people();
    if (!first) return t("issue.noAssignee");
    if (several()) return tn("issue.assigneeCount", people().length);
    return same(first, writes.viewer()) ? t("issue.assignedToYou") : t("issue.assignedTo", { name: first });
  };
  const press = () => {
    if (several()) return () => props.toggle("assignees");
    return allowed() ? () => picking.setOpen(true) : undefined;
  };
  const claim = () => allowed() && !people().length ? writes.viewer() : undefined;
  return <CardRow testID="issue-assignees-row" first bare={props.bare} label={label()} quiet={!people().length}
    lead={<If when={people()[0]} else={<Icon name="agent" size={16} tone="3" />}>{(login) => <Avatar size={16} name={login()} src={writes.avatarOf(login())} />}</If>}
    open={several() ? props.open("assignees") : undefined} onPress={press()}
    tail={<>
      <If when={claim()}>{(viewer) => <Button size="small" label={t("issue.assignToMe")} testID="issue-assign-me" onPress={() => void save([viewer()])} />}</If>
      <If when={allowed()}>
        <CandidatePicker label={t("issue.assign")} subject={t("issue.assignees")} testID="issue-assignees" picking={picking} load={writes.people} loading={t("forge.loadingPeople")} />
      </If>
    </>}>
    <Each of={people()} key={(login) => login}>
      {(login) => <View class="group h-7 min-w-0 flex-row items-center gap-2">
        <Avatar size={16} name={login()} src={writes.avatarOf(login())} />
        <Txt size="small" tone="2" lines={1} grow shrink>{login()}</Txt>
        <If when={allowed()}>
          <View class="opacity-0 group-hover:opacity-100 focus-within:opacity-100">
            <IconButton size={20} iconSize={14} icon="close" label={t("issue.unassign", { name: login() })}
              onPress={() => void save(people().filter((entry) => entry !== login()))} />
          </View>
        </If>
      </View>}
    </Each>
  </CardRow>;
}

function PullRequestsRow(props: CardProps) {
  const linked = () => props.detail.linkedPullRequests;
  const only = () => linked().length === 1 ? linked()[0] : undefined;
  const mark = (pr: IssuePullRequestView | undefined) => pr
    ? <Icon name={pullRequestIcon(pr)} size={16} tone={pullRequestTone({ state: pr.state, isDraft: false })} />
    : <Icon name="pull-request" size={16} tone="3" />;
  const number = (pr: IssuePullRequestView) => {
    const reference = pullRequestFromUrl(pr.url);
    return reference && t("pr.number", { number: reference.number });
  };
  const single = <T,>(read: (pr: IssuePullRequestView) => T) => {
    const pr = only();
    return pr && read(pr);
  };
  const note = (pr: IssuePullRequestView) => pr.closesIssue ? t("issue.closing") : t("issue.mentioned");
  const label = () => {
    const pr = only();
    if (pr) return pr.title;
    return linked().length ? tn("issue.pullRequestCount", linked().length) : t("issue.noPullRequest");
  };
  const press = () => {
    const pr = only();
    if (pr) return () => props.onPullRequest(pr);
    return linked().length ? () => props.toggle("pullRequests") : undefined;
  };
  return <CardRow testID="issue-pull-requests" bare={props.bare} label={label()} quiet={!linked().length} lead={mark(linked()[0])}
    prefix={single(number)} note={props.bare ? undefined : single(note)} leads={only() !== undefined}
    open={linked().length > 1 ? props.open("pullRequests") : undefined} onPress={press()}>
    <Each of={linked()} key={(pr) => pr.url}>
      {(pr) => <View class="-mx-1 h-7 min-w-0 flex-row"><Pressable shape="fill" label={pr().title} testID="issue-pull-request" onPress={() => props.onPullRequest(pr())}>
        <View class="min-w-0 flex-1 flex-row items-center gap-2 px-1">
          <Icon name={pullRequestIcon(pr())} size={14} tone={pullRequestTone({ state: pr().state, isDraft: false })} />
          <Txt size="small" tone="3" tabular>{number(pr())}</Txt>
          <Txt size="small" tone="2" lines={1} grow shrink>{pr().title}</Txt>
          <If when={!props.bare}><Txt size="small" tone="3">{note(pr())}</Txt></If>
        </View>
      </Pressable></View>}
    </Each>
  </CardRow>;
}

export function IssueCard(props: CardProps) {
  return <CardPanel testID="issue-card" bare={props.bare}>
    <AssigneesRow {...props} />
    <PullRequestsRow {...props} />
    <LabelsRow testID="issue-labels" labels={props.detail.labels} colors={props.detail.labelColors} allowed={props.writes.can("canLabel")} load={props.writes.labels}
      save={(labels) => props.writes.update({ labels })} bare={props.bare} open={props.open("labels")} toggle={() => props.toggle("labels")} />
  </CardPanel>;
}
