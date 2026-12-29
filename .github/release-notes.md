See how much room your computer has left. A tiny RAM, CPU and storage monitor with a mini view, live graphs and one-click quit.

## Which file do I need?

| You have | Download |
| --- | --- |
| A Mac (Apple silicon or Intel, macOS 12 or later) | the `.dmg` |
| Windows 10 or 11, most PCs | `windows-x64-setup.exe` |
| Windows on an Arm processor | `windows-arm64-setup.exe` |
| Ubuntu, Debian or Mint | `amd64.deb`, or `arm64.deb` for Arm |
| Another Linux | `x86_64.AppImage`, or `aarch64.AppImage` for Arm |

The `.zip` and `.tar.gz` files hold the program on its own, to run without installing.

## macOS

1. Open the `.dmg` and drag Headroom to Applications.
2. Open Headroom. macOS will say it can't check the app, because it isn't signed with a paid Apple developer account. Click **Done**.
3. Go to **System Settings > Privacy & Security**, scroll down, and click **Open Anyway**. You only do this once.

## Windows

1. Run the setup file. It installs just for you and doesn't ask for an administrator.
2. Windows SmartScreen may warn you, because the app isn't signed. Click **More info**, then **Run anyway**.

## Linux

AppImage: make it runnable, then open it.

```
chmod +x Headroom-*.AppImage
./Headroom-*.AppImage
```

If it says FUSE is missing, install `libfuse2`, or add `--appimage-extract-and-run`.

The AppImage and `.tar.gz` use your desktop's own libraries. If Headroom closes at once on an X11 desktop, install `libxkbcommon-x11-0` (`libxkbcommon-x11` on Fedora and Arch).

Debian package:

```
sudo apt install ./headroom_*.deb
```
