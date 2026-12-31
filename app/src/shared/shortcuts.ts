export const shortcuts = {
  newChat: "mod+n",
  search: "mod+k",
  settings: "mod+,",
  toggleSidebar: "mod+b",
  back: "mod+[",
  forward: "mod+]",
  workbench: "mod+alt+b",
  details: "mod+shift+b",
  maximize: "mod+alt+e",
  changes: "mod+shift+d",
  files: "mod+shift+f",
  terminal: "mod+j",
  sideChat: "mod+shift+s",
  closePane: "mod+w",
  reopenPane: "mod+shift+t",
  close: "escape",
  refreshDiff: "mod+r",
  diffStacked: "mod+alt+1",
  diffSplit: "mod+alt+2",
  diffWrap: "mod+alt+3",
  diffWhitespace: "mod+alt+4",
  diffCollapse: "mod+alt+5",
  diffTree: "mod+alt+6",
} as const;

export const sendShortcuts = { enter: "enter", "mod-enter": "mod+enter" } as const;
export const alternateSendShortcuts = { enter: "mod+enter", "mod-enter": "mod+shift+enter" } as const;
