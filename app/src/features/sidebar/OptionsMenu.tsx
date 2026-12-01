import { t } from "nsh/i18n";
import { Icon } from "../../ui/Icon";
import { Menu, MenuHeader, MenuIconTrigger, MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { stateIcon, stateLabel } from "./StatusGlyph";
import { filtersActive, markAllRead, resetFilters, rowStates, setSidebarView, sidebarView, toggleHidden } from "./view";

function groupingLabel(): string {
  return sidebarView().grouping === "none" ? t("sidebar.grouping.none") : t("sidebar.grouping.workspace");
}

function orderingLabel(): string {
  return sidebarView().ordering === "created" ? t("sidebar.ordering.created") : t("sidebar.ordering.updated");
}

function showLabel(): string {
  switch (sidebarView().show) {
    case "ten":
      return t("sidebar.show.ten");
    case "all":
      return t("sidebar.show.all");
    default:
      return t("sidebar.show.five");
  }
}

export function OptionsMenu() {
  return (
    <Menu
      testID="sidebar-options"
      label={t("sidebar.options")}
      align="start"
      width="default"
      trigger={
        <MenuIconTrigger icon="filter" size={24} iconSize={14} active={filtersActive()} testID="sidebar-options" />
      }
    >
      <SubMenu label={t("sidebar.grouping")} value={groupingLabel()} testID="sidebar-grouping">
        <MenuItem checkable checked={sidebarView().grouping === "workspace"} label={t("sidebar.grouping.workspace")} onSelect={() => setSidebarView({ grouping: "workspace" })} testID="sidebar-grouping-workspace" />
        <MenuItem checkable checked={sidebarView().grouping === "none"} label={t("sidebar.grouping.none")} onSelect={() => setSidebarView({ grouping: "none" })} testID="sidebar-grouping-none" />
      </SubMenu>
      <SubMenu label={t("sidebar.ordering")} value={orderingLabel()} testID="sidebar-ordering">
        <MenuItem checkable checked={sidebarView().ordering === "updated"} label={t("sidebar.ordering.updated")} onSelect={() => setSidebarView({ ordering: "updated" })} />
        <MenuItem checkable checked={sidebarView().ordering === "created"} label={t("sidebar.ordering.created")} onSelect={() => setSidebarView({ ordering: "created" })} />
      </SubMenu>
      <SubMenu label={t("sidebar.show")} value={showLabel()} testID="sidebar-show">
        <MenuItem checkable checked={sidebarView().show === "five"} label={t("sidebar.show.five")} onSelect={() => setSidebarView({ show: "five" })} />
        <MenuItem checkable checked={sidebarView().show === "ten"} label={t("sidebar.show.ten")} onSelect={() => setSidebarView({ show: "ten" })} />
        <MenuItem checkable checked={sidebarView().show === "all"} label={t("sidebar.show.all")} onSelect={() => setSidebarView({ show: "all" })} />
      </SubMenu>
      <MenuSeparator />
      <MenuHeader label={t("sidebar.filters")} action={filtersActive() ? t("sidebar.reset") : undefined} onAction={resetFilters} testID="sidebar-filters-reset" />
      <SubMenu label={t("sidebar.status")} dot={sidebarView().hidden.length > 0} testID="sidebar-status">
        <Each of={rowStates}>
          {(state) => (
            <MenuItem
              testID={`sidebar-status-${state()}`}
              checkable
              closeOnSelect={false}
              checked={!sidebarView().hidden.includes(state())}
              leading={<Icon name={stateIcon(state())} size={14} tone="2" />}
              label={stateLabel(state())}
              onSelect={() => toggleHidden(state())}
            />
          )}
        </Each>
      </SubMenu>
      <MenuItem
        testID="sidebar-archived"
        leading={<Icon name="archive" size={14} tone="2" />}
        checkable
        checked={sidebarView().archived}
        label={t("sidebar.archived")}
        onSelect={() => setSidebarView({ archived: !sidebarView().archived })}
      />
      <MenuSeparator />
      <MenuItem testID="sidebar-mark-read" icon="check-circle" label={t("sidebar.markAllRead")} onSelect={markAllRead} />
    </Menu>
  );
}
