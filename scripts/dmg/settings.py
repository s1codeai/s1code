import os

app = defines["app"]
name = os.path.basename(app)

files = [app]
symlinks = {"Applications": "/Applications"}
hide_extensions = [name]
icon = defines["icon"]
background = defines["background"]

format = "ULFO"
filesystem = "HFS+"
window_rect = ((200, 160), (660, 420))
default_view = "icon-view"
show_icon_preview = False
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
icon_size = 128
text_size = 12
icon_locations = {name: (170, 187), "Applications": (490, 187)}
