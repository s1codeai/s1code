import { computed } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { persist } from "../../shared/feedback";
import { saveAutoDone } from "../../store/settings";
import { Menu, MenuHeader, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, SubMenu } from "../../ui/Menu";
import { ruleForEveryMachine } from "../environments/everyMachine";
import { StatusGlyph, stateLabel } from "./StatusGlyph";
import { filtersActive, markAllRead, resetFilters, rowStates, setSidebarView, sidebarView, toggleHidden, type Grouping, type Ordering } from "./view";

const groupings: Record<Grouping, { label: () => string; testID: string }> = {
  workspace: { label: () => t("sidebar.grouping.workspace"), testID: "sidebar-grouping-workspace" },
  none: { label: () => t("sidebar.grouping.none"), testID: "sidebar-grouping-none" },
};

const orderings: Record<Ordering, () => string> = {
  updated: () => t("sidebar.ordering.updated"),
  created: () => t("sidebar.ordering.created"),
};

const groupingOrder: Grouping[] = ["workspace", "none"];
const orderingOrder: Ordering[] = ["updated", "created"];
const inactivityDays = [1, 3, 7, 14, 30];

const doneRules = ruleForEveryMachine();
const onMerge = computed(() => doneRules.value((settings) => settings.sidebarAutoDoneOnMerge));
const afterDays = computed(() => doneRules.value((settings) => settings.sidebarAutoDoneAfterDays));

const ruleText = (merge: boolean, days: number | null) => {
  if (days === null) return merge ? t("sidebar.autoDone.mergeOnly") : t("worktree.cleanup.off");
  return merge ? tn("sidebar.autoDone.both", days) : tn("sidebar.autoDone.idle", days);
};

function doneRule() {
  const [merge, idle] = [onMerge(), afterDays()];
  return merge.mixed || idle.mixed ? t("settings.mixed") : ruleText(merge.value === true, idle.value ?? null);
}

const doneRuleTexts = () => [t("settings.mixed"), t("worktree.cleanup.off"), ...inactivityDays.map((days) => ruleText(true, days))];
const statusCount = (shown: number) => shown < rowStates.length ? t("sidebar.show.count", { shown, total: rowStates.length }) : t("sidebar.show.all");

function AutoDoneMenu() {
  const disabled = () => !doneRules.writable();
  const merge = () => onMerge().value === true;
  const chosen = (days: number | null) => !afterDays().mixed && (afterDays().value ?? null) === days;
  const save = (change: Parameters<typeof saveAutoDone>[1]) => persist(doneRules.save((envId) => saveAutoDone(envId, change)));
  return (
    <SubMenu label={t("sidebar.autoDone")} value={doneRule()} values={doneRuleTexts()} testID="sidebar-auto-done">
      <MenuItem compact checkable="multiple" checkSlot closeOnSelect={false} testID="sidebar-auto-merge"
        label={t("sidebar.autoDone.merge")} checked={merge()} disabled={disabled()}
        onSelect={() => save({ onMerge: !merge() })} />
      <MenuSeparator />
      <MenuHeader label={t("sidebar.autoDone.byTime")} />
      <Each of={inactivityDays}>
        {(day) => (
          <MenuItem compact checkable closeOnSelect={false} testID={`sidebar-auto-days-${day()}`}
            label={tn("sidebar.autoDone.days", day())} checked={chosen(day())} disabled={disabled()}
            onSelect={() => save({ afterDays: day() })} />
        )}
      </Each>
      <MenuItem compact checkable closeOnSelect={false} testID="sidebar-auto-never"
        label={t("sidebar.autoDone.never")} checked={chosen(null)} disabled={disabled()}
        onSelect={() => save({ afterDays: null })} />
      <If when={doneRules.note()}>
        {(text) => (
          <>
            <MenuSeparator />
            <MenuNote text={text()} testID="sidebar-auto-not-applied" />
          </>
        )}
      </If>
    </SubMenu>
  );
}

export function OptionsMenu() {
  return (
    <Menu
      label={t("sidebar.options")}
      align="start"
      trigger={
        <MenuIconTrigger icon="filter" active={filtersActive()} testID="sidebar-options" />
      }
    >
      <SubMenu label={t("sidebar.grouping")} value={groupings[sidebarView().grouping].label()} values={groupingOrder.map((grouping) => groupings[grouping].label())} testID="sidebar-grouping">
        <Each of={groupingOrder}>
          {(grouping) => (
            <MenuItem compact
              checkable
              checked={sidebarView().grouping === grouping()}
              label={groupings[grouping()].label()}
              onSelect={() => setSidebarView({ grouping: grouping() })}
              testID={groupings[grouping()].testID}
            />
          )}
        </Each>
      </SubMenu>
      <SubMenu label={t("sidebar.ordering")} value={orderings[sidebarView().ordering]()} values={orderingOrder.map((ordering) => orderings[ordering]())} testID="sidebar-ordering">
        <Each of={orderingOrder}>
          {(ordering) => (
            <MenuItem compact checkable checked={sidebarView().ordering === ordering()} label={orderings[ordering()]()} onSelect={() => setSidebarView({ ordering: ordering() })} />
          )}
        </Each>
      </SubMenu>
      <SubMenu label={t("sidebar.status")} testID="sidebar-status"
        value={statusCount(rowStates.length - sidebarView().hidden.length)} values={[statusCount(rowStates.length), statusCount(0)]}>
        <Each of={rowStates}>
          {(state) => (
            <MenuItem
              testID={`sidebar-status-${state()}`}
              compact checkable="multiple" checkSlot
              closeOnSelect={false}
              checked={!sidebarView().hidden.includes(state())}
              leading={<StatusGlyph state={state()} />}
              label={stateLabel(state())}
              onSelect={() => toggleHidden(state())}
            />
          )}
        </Each>
      </SubMenu>
      <MenuSeparator />
      <AutoDoneMenu />
      <MenuSeparator />
      <MenuItem compact testID="sidebar-mark-read" label={t("sidebar.markAllRead")} onSelect={markAllRead} />
      <MenuItem compact testID="sidebar-filters-reset" label={t("sidebar.reset")} onSelect={resetFilters} />
    </Menu>
  );
}
