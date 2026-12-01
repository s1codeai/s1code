import terminal from "../../assets/icons/terminal.svg";
import cube from "../../assets/icons/cube.svg";
import chat from "../../assets/icons/chat.svg";
import keyboard from "../../assets/icons/keyboard.svg";
import laptop from "../../assets/icons/laptop.svg";
import info from "../../assets/icons/info.svg";
import refresh from "../../assets/icons/refresh.svg";
import trash from "../../assets/icons/trash.svg";
import external from "../../assets/icons/external.svg";
import archive from "../../assets/icons/archive.svg";
import arrowRight from "../../assets/icons/arrow-right.svg";
import arrowUp from "../../assets/icons/arrow-up.svg";
import back from "../../assets/icons/back.svg";
import check from "../../assets/icons/check.svg";
import chevronDown from "../../assets/icons/chevron-down.svg";
import chevronRight from "../../assets/icons/chevron-right.svg";
import close from "../../assets/icons/close.svg";
import compose from "../../assets/icons/compose.svg";
import copy from "../../assets/icons/copy.svg";
import diff from "../../assets/icons/diff.svg";
import folder from "../../assets/icons/folder.svg";
import folderOpen from "../../assets/icons/folder-open.svg";
import folderPlus from "../../assets/icons/folder-plus.svg";
import fork from "../../assets/icons/fork.svg";
import menu from "../../assets/icons/menu.svg";
import more from "../../assets/icons/more.svg";
import panel from "../../assets/icons/panel.svg";
import plus from "../../assets/icons/plus.svg";
import replay from "../../assets/icons/replay.svg";
import search from "../../assets/icons/search.svg";
import sliders from "../../assets/icons/sliders.svg";
import stop from "../../assets/icons/stop.svg";

export const icons = {
  terminal,
  cube,
  chat,
  keyboard,
  laptop,
  info,
  refresh,
  trash,
  external,
  archive,
  "arrow-right": arrowRight,
  "arrow-up": arrowUp,
  back,
  check,
  "chevron-down": chevronDown,
  "chevron-right": chevronRight,
  close,
  compose,
  copy,
  diff,
  folder,
  "folder-open": folderOpen,
  "folder-plus": folderPlus,
  fork,
  menu,
  more,
  panel,
  plus,
  replay,
  search,
  sliders,
  stop,
};

export type IconName = keyof typeof icons;
