<div align="center">

<img src="assets/icon.png" width="128" alt="Headroom app icon: a stack of memory cells, five of them lit">

# Headroom

**See how much room your computer has left.**

A tiny RAM, CPU and storage monitor for macOS, Windows and Linux, with a mini view<br>by the clock, live graphs and one-click quit. Written in Rust.

[**Download**](https://github.com/chinmayraj28/headroom/releases/latest) &nbsp;·&nbsp; [Three looks](#three-looks) &nbsp;·&nbsp; [What it costs](#what-it-costs) &nbsp;·&nbsp; [Build it](#build-it)

<img src="assets/readme/signal.png" alt="Headroom's Signal look: the Advanced window, the Simple window and the menu bar mini view, all showing a healthy Mac with 4.9 GB free">

</div>

## One word, one colour

Most monitors show you numbers and leave you to work out if they're bad. Headroom just tells you.

<img src="assets/readme/health.png" alt="The four health states side by side: Healthy in mint, Busy in yellow, Strained in orange, Critical in red">

A full computer isn't always a struggling one, so Headroom starts from the system's own signs of memory pressure, then looks at how full your RAM is and how much has spilled onto the disk. Each block is about 1 GB of your RAM (more on very large machines).

## What it does

- **Mini view.** Click the icon in the menu bar or tray for your status, key numbers and the biggest apps.
- **Quit anything.** One click asks an app to quit. If it ignores you, hold the button to force it. What the system needs to run can't be quit by accident.
- **Whole apps, not scattered helpers.** Chrome's 19 processes show up as one Chrome. Switch to single processes when you want them.
- **Graphs when you want them.** Memory, every CPU core, storage, network, graphics and battery, over the last minute or five.
- **Plain English.** Click `WindowServer`, `svchost.exe`, `systemd` or many others to read what they actually do.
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

Get the file for your system from [Releases](https://github.com/chinmayraj28/headroom/releases/latest).

**macOS 12 or later.** Open the `.dmg` and drag Headroom to Applications. The first time you open it, macOS says it can't check the app, because it isn't signed with a paid Apple developer account. Click **Done**, then go to **System Settings > Privacy & Security** and click **Open Anyway**.

**Windows 10 or 11.** Run the `setup.exe` (`x64` for most PCs, `arm64` for Snapdragon ones). If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**. The app isn't signed there either.

**Linux.** Install the `.deb` on Debian or Ubuntu, or make the `.AppImage` executable and run it anywhere else. On GNOME, the tray icon needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/). Without it, closing the window quits Headroom.

You only do this once. After that, Headroom offers new versions itself, except when it was installed from the `.deb`.

## What it costs

A memory monitor shouldn't be the thing using your memory.

| Window open | Memory | Processor |
| --- | --- | --- |
| macOS | **20 MB** | 0.9% of one core |
| Windows | **11 MB** | 0.3% of one core |
| Linux | **10 MB** | 0.3% of one core |

With only the icon showing, it takes 11 MB or less and next to no processor time. Measured with live data on GitHub's test machines (Linux on a virtual desktop), using each system's own idea of an app's memory.

There's no web view and no GPU context. Headroom draws every pixel itself, only when something changes, and gives the window's memory back when you close it.

## Shortcuts

| Keys | |
| --- | --- |
| <kbd>⌘</kbd> <kbd>F</kbd> | Find an app or process |
| <kbd>⌘</kbd> <kbd>1</kbd> to <kbd>7</kbd> | Jump to a page |
| <kbd>↑</kbd> <kbd>↓</kbd> then <kbd>Return</kbd> | Pick an app and open its menu |
| <kbd>⌘</kbd> <kbd>,</kbd> | Settings |
| <kbd>⌘</kbd> <kbd>W</kbd> | Close the window, keep the icon |

On Windows and Linux, use <kbd>Ctrl</kbd> instead of <kbd>⌘</kbd>.

## Build it

You need [Rust](https://rustup.rs).

```bash
git clone https://github.com/chinmayraj28/headroom
```

```bash
cd headroom && cargo run --release
```

To make the packages people download, run `scripts/bundle.sh --dmg` on a Mac, `scripts/package-windows.ps1` on Windows, or `scripts/package-linux.sh` on Linux. The interface also renders to images without a window, using sample data:

```bash
cargo run --example preview -- preview
```

| Folder | What's in it |
| --- | --- |
| `src/platform` | Reads each system directly: Mach and IOKit, the Windows API, or `/proc` and `/sys` |
| `src/ui` | The whole interface, drawn in software |
| `src/shell` | Window, tray icon and the timing of it all |
| `src/update` | Finds, checks and installs new versions |

## Good to know

- On macOS and Linux, an app's memory includes what has been compressed or moved to disk for it. So apps can add up to more than your computer has.
- On macOS, processes owned by the system report slightly different memory numbers than Activity Monitor does.
- Updates are checked against the fingerprint GitHub publishes for each file. There is no separate signature.
- Screen readers can't read the window yet, because the interface is custom drawn. Help with this is very welcome.

## License

[MIT](LICENSE). The typeface is [Geist](https://github.com/vercel/geist-font), under the [SIL Open Font License](assets/fonts/OFL.txt). Screenshots use sample data. App names belong to their owners.
