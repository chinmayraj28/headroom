<div align="center">

<img src="assets/icon.png" width="128" alt="Headroom app icon: a stack of memory cells, five of them lit">

# Headroom

**See how much room your Mac has left.**

A tiny RAM, CPU and storage monitor for macOS, with a menu bar mini view,<br>live graphs and one-click quit. Written in Rust.

[**Download for Mac**](https://github.com/chinmayraj28/headroom/releases/latest) &nbsp;·&nbsp; [Three looks](#three-looks) &nbsp;·&nbsp; [What it costs](#what-it-costs) &nbsp;·&nbsp; [Build it](#build-it)

<img src="assets/readme/signal.png" alt="Headroom's Signal look: the Advanced window, the Simple window and the menu bar mini view, all showing a healthy Mac with 4.9 GB free">

</div>

## One word, one colour

Most monitors show you numbers and leave you to work out if they're bad. Headroom just tells you.

<img src="assets/readme/health.png" alt="The four health states side by side: Healthy in mint, Busy in yellow, Strained in orange, Critical in red">

A full Mac isn't always a struggling one, so Headroom starts from macOS's own memory pressure reading, then looks at how full your RAM is and how much has spilled onto the disk. Each block is about 1 GB of your RAM (more on very large Macs).

## What it does

- **Menu bar mini view.** Click the icon for your status, key numbers and the biggest apps.
- **Quit anything.** One click asks an app to quit. If it ignores you, hold the button to force it. What macOS needs to run can't be quit by accident.
- **Whole apps, not scattered helpers.** Chrome's 19 processes show up as one Chrome. Switch to single processes when you want them.
- **Graphs when you want them.** Memory, every CPU core, storage, network, graphics and battery, over the last minute or five.
- **Plain English.** Click `WindowServer`, `mds_stores` or about 90 others to read what they actually do.
- **What's taking up space.** Adds up your main folders when you ask, and never in the background.
- **Private.** No account and no tracking. It only goes online to ask GitHub for a newer version, once a day, and you can turn that off.
- **Updates itself.** When a new version is out, one click installs it and restarts Headroom.

## Three looks

Pick one in Settings. Each has a Simple view, an Advanced view and its own mini view, in light and dark.

### Signal

The window turns the colour of its health. Shown at the top of this page.

### Dial

One big gauge, and a board of graphs behind it.

<img src="assets/readme/dial.png" alt="Headroom's Dial look: a board of coloured graphs, a large memory gauge and the matching mini view">

### Map

Every app is a tile. Bigger means more memory, warmer means busier.

<img src="assets/readme/map.png" alt="Headroom's Map look: apps drawn as tiles sized by memory, beside live graphs and the matching mini view">

## Install

1. Download the `.dmg` from [Releases](https://github.com/chinmayraj28/headroom/releases/latest), open it, and drag Headroom to Applications.
2. Open Headroom. macOS will say it can't check the app, because it isn't signed with a paid Apple developer account. Click **Done**.
3. Go to **System Settings > Privacy & Security**, scroll down, and click **Open Anyway**. You only do this once.

Works on Apple silicon and Intel Macs with macOS 12 or later.

## What it costs

A memory monitor shouldn't be the thing using your memory.

| | Memory | CPU |
| --- | --- | --- |
| Menu bar only | **11 MB** | about 0% |
| Window open | **20 MB** | 0.9% of one core |

Measured on a GitHub-hosted Apple silicon Mac with live data, using the figure Activity Monitor calls "Memory". `scripts/measure.sh` repeats it on yours.

There's no web view and no GPU context. Headroom draws every pixel itself, only when something changes, and frees the window's memory when you close it.

## Shortcuts

| Keys | |
| --- | --- |
| <kbd>⌘</kbd> <kbd>F</kbd> | Find an app or process |
| <kbd>⌘</kbd> <kbd>1</kbd> to <kbd>7</kbd> | Jump to a page |
| <kbd>↑</kbd> <kbd>↓</kbd> then <kbd>Return</kbd> | Pick an app and open its menu |
| <kbd>⌘</kbd> <kbd>,</kbd> | Settings |
| <kbd>⌘</kbd> <kbd>W</kbd> | Close the window, keep the menu bar icon |

## Build it

You need [Rust](https://rustup.rs) and Xcode's command line tools.

```bash
git clone https://github.com/chinmayraj28/headroom
```

```bash
cd headroom && scripts/bundle.sh && open dist/Headroom.app
```

No Mac to hand? The interface renders anywhere, using sample data:

```bash
cargo run --example preview -- preview
```

| Folder | What's in it |
| --- | --- |
| `src/platform/macos` | Reads the Mac directly: Mach, sysctl, libproc and IOKit |
| `src/ui` | The whole interface, drawn in software |
| `src/shell` | Window, menu bar item and the timing of it all |

## Good to know

- An app's memory includes what macOS has compressed or moved to disk for it, the same as in Activity Monitor. So apps can add up to more than your Mac has.
- Processes owned by the system report slightly different memory numbers than Activity Monitor does.
- VoiceOver can't read the window yet, because the interface is custom drawn. Help with this is very welcome.

## License

[MIT](LICENSE). The typeface is [Geist](https://github.com/vercel/geist-font), under the [SIL Open Font License](assets/fonts/OFL.txt). Screenshots use sample data. App names belong to their owners.
