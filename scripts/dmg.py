"""How the disk image's window looks. Read by dmgbuild; see bundle.sh."""

app = defines["app"]  # noqa: F821 (provided by dmgbuild)

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = "assets/AppIcon.icns"
# background@2x.png beside it is picked up for Retina displays.
background = "assets/dmg/background.png"

# The picture is 660 x 420; the rest is the title bar.
window_rect = ((240, 160), (660, 452))
default_view = "icon-view"
show_pathbar = False
show_status_bar = False
show_sidebar = False
show_toolbar = False

icon_size = 112
text_size = 13
icon_locations = {"Headroom.app": (160, 190), "Applications": (500, 190)}
hide_extensions = ["Headroom.app"]
