import terminal from "../../assets/icons/terminal.svg";
import cube from "../../assets/icons/cube.svg";
import chat from "../../assets/icons/chat.svg";
import keyboard from "../../assets/icons/keyboard.svg";
import cloud from "../../assets/icons/cloud.svg";
import laptop from "../../assets/icons/laptop.svg";
import info from "../../assets/icons/info.svg";
import refresh from "../../assets/icons/refresh.svg";
import reply from "../../assets/icons/reply.svg";
import trash from "../../assets/icons/trash.svg";
import external from "../../assets/icons/external.svg";
import archive from "../../assets/icons/archive.svg";
import arrowRight from "../../assets/icons/arrow-right.svg";
import arrowUp from "../../assets/icons/arrow-up.svg";
import back from "../../assets/icons/back.svg";
import check from "../../assets/icons/check.svg";
import chevronDown from "../../assets/icons/chevron-down.svg";
import chevronRight from "../../assets/icons/chevron-right.svg";
import chevronLeft from "../../assets/icons/chevron-left.svg";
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
import sidebar from "../../assets/icons/sidebar.svg";
import plus from "../../assets/icons/plus.svg";
import search from "../../assets/icons/search.svg";
import sliders from "../../assets/icons/sliders.svg";
import stop from "../../assets/icons/stop.svg";

import pin from "../../assets/icons/pin.svg";
import pinOff from "../../assets/icons/pin-off.svg";
import filter from "../../assets/icons/filter.svg";
import pencil from "../../assets/icons/pencil.svg";
import alertCircle from "../../assets/icons/alert-circle.svg";
import xCircle from "../../assets/icons/x-circle.svg";
import checkCircle from "../../assets/icons/check-circle.svg";
import bell from "../../assets/icons/bell.svg";
import loader from "../../assets/icons/loader.svg";
import dashedCircle from "../../assets/icons/dashed-circle.svg";
import unarchive from "../../assets/icons/unarchive.svg";
import arrowDown from "../../assets/icons/arrow-down.svg";
import shield from "../../assets/icons/shield.svg";
import zap from "../../assets/icons/zap.svg";
import file from "../../assets/icons/file.svg";
import maximize from "../../assets/icons/maximize.svg";
import details from "../../assets/icons/details.svg";
import branch from "../../assets/icons/branch.svg";
import pullRequest from "../../assets/icons/pull-request.svg";
import code from "../../assets/icons/code.svg";
import minimize from "../../assets/icons/minimize.svg";
export const icons = {
  file,
  details,
  branch,
  "pull-request": pullRequest,
  code,
  maximize,
  minimize,
  pin,
  "pin-off": pinOff,
  filter,
  pencil,
  "alert-circle": alertCircle,
  "x-circle": xCircle,
  "check-circle": checkCircle,
  bell,
  loader,
  "dashed-circle": dashedCircle,
  unarchive,
  "arrow-down": arrowDown,
  shield,
  zap,
  terminal,
  cube,
  chat,
  keyboard,
  laptop,
  cloud,
  info,
  refresh,
  reply,
  trash,
  external,
  archive,
  "arrow-right": arrowRight,
  "arrow-up": arrowUp,
  back,
  check,
  "chevron-down": chevronDown,
  "chevron-right": chevronRight,
  "chevron-left": chevronLeft,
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
  sidebar,
  plus,
  search,
  sliders,
  stop,
};

export type IconName = keyof typeof icons;
