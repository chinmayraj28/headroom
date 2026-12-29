//! Plain-language descriptions of common background processes.

/// What the process called `name` does, if it is one we know.
pub fn describe(name: &str) -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    let found = macos(name);
    #[cfg(windows)]
    let found = windows(name);
    #[cfg(target_os = "linux")]
    let found = linux(name);
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    let found = find(SHARED, name);
    found.or_else(|| describe_helper(name))
}

#[cfg(any(target_os = "macos", test))]
fn macos(name: &str) -> Option<&'static str> {
    find(MACOS, name).or_else(|| find(SHARED, name))
}

/// Windows ignores case in file names, and a process may be listed with or without ".exe".
#[cfg(any(windows, test))]
fn windows(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    find(WINDOWS, stem).or_else(|| find(SHARED, stem))
}

/// The kernel keeps only the first 15 bytes of a process name, so a name of that
/// length also matches a longer one that begins with it, if only one does.
#[cfg(any(target_os = "linux", test))]
fn linux(name: &str) -> Option<&'static str> {
    const KEPT: usize = 15;
    find(LINUX, name).or_else(|| find(SHARED, name)).or_else(|| {
        if name.len() != KEPT {
            return None;
        }
        let mut longer = LINUX.iter().filter(|(known, _)| known.starts_with(name));
        match (longer.next(), longer.next()) {
            (Some(&(_, text)), None) => Some(text),
            _ => None,
        }
    })
}

fn find(table: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    table.binary_search_by_key(&name, |&(known, _)| known).ok().map(|index| table[index].1)
}

/// Apps split their work into helper processes named after the app.
fn describe_helper(name: &str) -> Option<&'static str> {
    match name {
        n if n.ends_with("Helper (Renderer)") => Some(RENDERER_HELPER),
        n if n.ends_with("Helper (GPU)") => Some(GPU_HELPER),
        n if n.ends_with("Helper (Plugin)") => Some(PLUGIN_HELPER),
        n if n.ends_with("Helper") => Some(HELPER),
        _ => None,
    }
}

const RENDERER_HELPER: &str = "A tab or window inside the app named at the start.";
const GPU_HELPER: &str = "Draws graphics for the app named at the start.";
const PLUGIN_HELPER: &str = "Runs add-ons or background work for the app named at the start.";
const HELPER: &str = "A background helper for the app named at the start.";

// Every table is sorted by name (byte order) so it can be binary searched.

/// Programs that look the same on every system.
const SHARED: &[(&str, &str)] = &[
    ("bash", "A command shell that runs the commands and scripts you give it."),
    ("cargo", "Rust's build tool, compiling or running a project."),
    ("docker", "The command line tool for running apps in containers."),
    ("ffmpeg", "Converts or processes video and sound, often on behalf of another app."),
    ("git", "Keeps track of changes to source code, often run by editors and developer tools."),
    ("java", "Runs a program written in Java, such as a developer tool, server or game."),
    ("node", "Runs JavaScript programs, often developer tools or local servers."),
    ("npm", "Installs and runs JavaScript packages."),
    ("perl", "Runs a Perl program or script."),
    ("python", "Runs a Python program or script."),
    ("python3", "Runs a Python program or script."),
    ("ruby", "Runs a Ruby program or script."),
    ("rustc", "The Rust compiler turning source code into a program."),
    ("ssh", "A secure connection from this computer to another one."),
];

/// macOS processes.
#[cfg(any(target_os = "macos", test))]
const MACOS: &[(&str, &str)] = &[
    ("AMPDeviceDiscoveryAgent", "Watches for an iPhone or iPad you connect, so your Mac can sync with it."),
    ("AirPlayUIAgent", "Shows the on-screen controls and messages for AirPlay."),
    ("AirPlayXPCHelper", "Helps send sound and video to AirPlay speakers and TVs."),
    ("AppleSpell", "Checks your spelling and grammar as you type."),
    ("BiomeAgent", "Keeps a history of how you use your Mac, used to make suggestions."),
    ("CommCenter", "Handles phone and cellular features shared with your iPhone."),
    ("ContextStoreAgent", "Keeps track of what you are doing so apps can offer timely suggestions."),
    ("ControlCenter", "Runs Control Center and the status icons at the top of your screen."),
    ("CursorUIViewService", "Shows the small pop-ups beside the text cursor, such as the language switcher."),
    ("Dock", "Runs the Dock and Mission Control."),
    ("Finder", "Shows your files, folders and desktop icons."),
    ("IntelligencePlatformComputeService", "Studies data on your Mac to power smart suggestions."),
    ("MenuBarAgent", "Manages the items shown in the menu bar."),
    ("NotificationCenter", "Shows notifications and widgets."),
    ("Spotlight", "The search box that finds apps and files on your Mac."),
    ("SystemUIServer", "Draws some of the icons on the right side of the menu bar."),
    ("Terminal", "The app where you type text commands to your Mac."),
    ("ViewBridgeAuxiliary", "Helps apps show windows that are drawn by another process, like file pickers."),
    ("WiFiAgent", "Runs the Wi-Fi menu and asks you for network passwords."),
    ("WindowManager", "Arranges windows, including Stage Manager and window tiling."),
    ("WindowServer", "Draws everything you see on screen. Busy when windows move or many displays are on."),
    ("XprotectService", "Apple's built-in malware scanner checking apps and files."),
    ("accountsd", "Manages the online accounts you added, such as email and calendars."),
    ("airportd", "Looks after your Wi-Fi connection."),
    ("akd", "Handles signing in with your Apple Account."),
    ("amsaccountsd", "Handles your account for the App Store, Music and other Apple services."),
    ("aned", "Runs the Neural Engine, the part of the chip used for machine learning."),
    ("apfsd", "Does upkeep for the file system that stores everything on your disk."),
    ("appleaccountd", "Keeps your Apple Account details up to date."),
    ("appleeventsd", "Passes commands between apps, for example when a script controls an app."),
    ("apsd", "Receives push notifications from Apple's servers."),
    ("assistantd", "The part of Siri that handles your requests."),
    ("audioanalyticsd", "Collects statistics about how audio is working."),
    ("backupd", "Time Machine backing up your Mac."),
    ("bird", "Syncs iCloud Drive files. Busy when lots of files are uploading or downloading."),
    ("bluetoothd", "Manages Bluetooth devices such as keyboards, mice and headphones."),
    ("callservicesd", "Handles FaceTime calls and phone calls passed through your iPhone."),
    ("cfprefsd", "Saves and loads the settings of your apps and the system."),
    ("cloudd", "Syncs app data with iCloud."),
    ("com.apple.WebKit.GPU", "Draws graphics and video for web pages in Safari and other apps."),
    ("com.apple.WebKit.Networking", "Downloads web content for Safari and other apps that show web pages."),
    ("com.apple.WebKit.WebContent", "A web page open in Safari or in an app. Heavy pages use more memory."),
    ("configd", "Keeps track of system settings, especially network changes."),
    ("coreaudiod", "Handles all sound going in and out of your Mac."),
    ("coreservicesd", "Keeps track of apps and files, and which app opens what."),
    ("corespotlightd", "Lets apps add their content, like emails, to Spotlight search."),
    ("diskarbitrationd", "Notices when disks are plugged in and makes them available."),
    ("distnoted", "Passes short messages between apps and the system."),
    ("duetexpertd", "Guesses what you might do next, to power suggestions."),
    ("fseventsd", "Records file changes so apps like Spotlight and Time Machine notice them."),
    ("iconservicesagent", "Creates and caches the icons you see for apps and files."),
    ("kernel_task", "The core of macOS. It may show high CPU on purpose to help cool a hot Mac."),
    ("knowledge-agent", "Keeps a record of app usage that powers Siri suggestions."),
    ("launchd", "The first process to start. It launches and restarts everything else."),
    ("locationd", "Works out where your Mac is for apps you allow."),
    ("logd", "Collects the diagnostic messages written by apps and the system."),
    ("loginwindow", "Handles logging in and out, and the screen lock."),
    ("lsd", "Remembers which apps are installed and which one opens each file type."),
    ("mdbulkimport", "Indexes many files at once for Spotlight search."),
    ("mds", "Runs Spotlight indexing so search works. Busy after updates or large file changes."),
    ("mds_stores", "Saves the Spotlight search index. Busy while files are being indexed."),
    ("mdworker_shared", "Reads inside files so Spotlight can search them."),
    ("mediaanalysisd", "Scans photos and videos to recognise text, faces and objects."),
    ("nsurlsessiond", "Downloads and uploads files in the background for apps."),
    ("opendirectoryd", "Looks up user accounts and checks passwords."),
    ("photoanalysisd", "Recognises people and scenes in Photos, usually while your Mac is idle."),
    ("photolibraryd", "Manages your Photos library and its syncing."),
    ("powerd", "Manages power, battery and sleep."),
    ("rapportd", "Connects your Mac with your nearby Apple devices."),
    ("runningboardd", "Keeps track of running apps and what resources each may use."),
    ("secd", "Manages your Keychain of saved passwords and its iCloud syncing."),
    ("securityd", "Guards your Keychain, passwords and encryption keys."),
    ("sharingd", "Runs AirDrop, Handoff and other sharing features."),
    ("sirittsd", "Produces the spoken voice for Siri and text to speech."),
    ("softwareupdated", "Checks for and installs macOS updates."),
    ("suggestd", "Finds contacts and events in your mail and messages to suggest them."),
    ("symptomsd", "Watches for network problems."),
    ("syspolicyd", "Checks that apps are safe to open before they run."),
    ("tccd", "Manages privacy permissions, such as access to your camera or files."),
    ("thermalmonitord", "Watches temperatures and slows things down if your Mac gets too hot."),
    ("timed", "Keeps the clock accurate."),
    ("triald", "Downloads Apple's updates and experiments for some built-in features."),
    ("trustd", "Checks security certificates so connections and apps can be trusted."),
    ("universalaccessd", "Runs accessibility features such as zoom."),
    ("usbd", "Manages USB devices."),
    ("zsh", "The standard command shell that runs inside Terminal windows."),
];

/// Windows processes, in lower case and without ".exe".
#[cfg(any(windows, test))]
const WINDOWS: &[(&str, &str)] = &[
    ("applicationframehost", "Draws the window frames for some apps, such as Settings."),
    ("audiodg", "Processes sound and audio effects, kept apart from other programs."),
    ("backgroundtaskhost", "Runs background work for apps from the Microsoft Store."),
    ("chrome", "The Google Chrome web browser. Each tab and add-on runs as its own process."),
    ("cmd", "The classic Windows command prompt."),
    ("compattelrunner", "Collects compatibility and diagnostic data for Microsoft."),
    ("conhost", "Draws the window for command line programs."),
    ("csrss", "A vital part of Windows that helps run programs and shut them down."),
    ("ctfmon", "Handles typing input, such as keyboard languages and handwriting."),
    ("dashost", "Connects Windows to devices you pair, such as wireless printers."),
    ("dllhost", "Runs add-on components for other programs, such as making thumbnails."),
    ("dwm", "Draws your windows and effects on screen (Desktop Window Manager)."),
    ("explorer", "The desktop, taskbar, Start menu button and File Explorer windows."),
    ("firefox", "The Firefox web browser."),
    ("fontdrvhost", "Runs font drivers in a restricted space, for safety."),
    ("gamebar", "The Xbox Game Bar overlay for games."),
    ("gamebarpresencewriter", "Records which game you are playing, for the Xbox Game Bar."),
    ("lockapp", "Shows the lock screen."),
    ("logonui", "Shows the screen where you sign in."),
    ("lsaiso", "Keeps sign-in secrets isolated from the rest of Windows."),
    ("lsass", "Checks passwords and handles signing in."),
    ("memory compression", "Squeezes memory that is not in use so more fits in RAM. Normal and helpful."),
    ("mousocoreworker", "Looks for and schedules Windows updates."),
    ("mpdefendercoreservice", "A background service of Microsoft Defender."),
    ("msedge", "The Microsoft Edge web browser."),
    ("msedgewebview2", "Shows web content inside other apps. It uses the Edge browser engine."),
    ("msiexec", "Windows Installer, installing or removing a program."),
    ("msmpeng", "Microsoft Defender scanning for malware. Busy during scans and big file changes."),
    ("nissrv", "Part of Microsoft Defender that watches network traffic for attacks."),
    ("onedrive", "Syncs your files with OneDrive online storage."),
    ("openconsole", "Draws the window for command line programs, used by Windows Terminal."),
    ("phoneexperiencehost", "Phone Link, which connects your phone to this PC."),
    ("powershell", "Windows PowerShell, running commands and scripts."),
    ("pwsh", "PowerShell, running commands and scripts."),
    ("registry", "Holds the Windows registry, the database of settings, in memory."),
    ("rundll32", "Runs code stored in a library file on behalf of another program."),
    ("runtimebroker", "Checks what permissions apps from the Microsoft Store are using."),
    ("searchapp", "Runs the search box and its results."),
    ("searchfilterhost", "Pulls the text out of files for the Windows search index."),
    ("searchhost", "Runs the search box and its results."),
    ("searchindexer", "Indexes your files so search is fast. Busy after many files change."),
    ("searchprotocolhost", "Reads files and email so Windows search can index them."),
    ("secure system", "The protected part of Windows that keeps sign-in secrets apart from everything else."),
    ("securityhealthservice", "Keeps track of the state shown in Windows Security."),
    ("securityhealthsystray", "The Windows Security icon in the taskbar corner."),
    ("services", "Starts, stops and looks after Windows background services."),
    ("sgrmbroker", "Watches that core parts of Windows have not been tampered with."),
    ("shellexperiencehost", "Draws parts of the desktop, such as notification and quick settings panels."),
    ("sihost", "Runs parts of the desktop, such as the taskbar pop-ups and notifications."),
    ("smartscreen", "Checks downloads and apps for known threats before they run."),
    ("smss", "Starts and manages Windows sign-in sessions."),
    ("spoolsv", "Manages printing and the print queue."),
    ("sppsvc", "Checks that Windows and Office are activated."),
    ("startmenuexperiencehost", "Runs the Start menu."),
    ("svchost", "Hosts one or more Windows services. It is normal to see many of these."),
    ("system", "The core of Windows, including much of the work its drivers do."),
    ("system idle process", "Not a real program. It stands for the time the processor has nothing to do."),
    ("systemsettings", "The Windows Settings app."),
    ("systemsettingsbroker", "Makes changes on behalf of the Settings app."),
    ("taskhostw", "Runs scheduled and background tasks on behalf of Windows."),
    ("taskmgr", "Task Manager, the built-in view of what is running."),
    ("textinputhost", "Shows the emoji panel, clipboard history and touch keyboard."),
    ("tiworker", "Installs Windows updates and parts. Can be busy for a while, then stops."),
    ("trustedinstaller", "Installs and repairs Windows components, mostly during updates."),
    ("usoclient", "Asks Windows Update to check for and install updates."),
    ("vmmem", "The memory and processor used by a virtual machine, such as WSL."),
    ("vmmemwsl", "The memory and processor used by Windows Subsystem for Linux."),
    ("werfault", "Records details when a program crashes (Windows Error Reporting)."),
    ("widgets", "Runs the Widgets board on the taskbar."),
    ("windowsterminal", "The app where you type text commands."),
    ("wininit", "Starts the main Windows system processes when the computer boots."),
    ("winlogon", "Handles signing in and out, and the lock screen."),
    ("wmiprvse", "Answers programs asking about your hardware and system (Windows Management)."),
    ("wuauclt", "Part of Windows Update."),
    ("wudfhost", "Runs drivers for devices such as sensors and USB gadgets."),
];

/// Linux processes, by their full names.
#[cfg(any(target_os = "linux", test))]
const LINUX: &[(&str, &str)] = &[
    ("ModemManager", "Manages mobile broadband modems."),
    ("NetworkManager", "Manages wired, Wi-Fi and VPN connections."),
    ("Xorg", "The display server that draws your screen and reads keyboard and mouse."),
    ("Xwayland", "Lets older apps made for X11 run on Wayland."),
    ("accounts-daemon", "Manages the user accounts on this computer."),
    ("agetty", "Waits for someone to sign in on a text console."),
    ("at-spi2-registryd", "Helps screen readers and other accessibility tools see apps."),
    ("atd", "Runs tasks you scheduled for a later time."),
    ("auditd", "Records security events in a log."),
    ("avahi-daemon", "Finds printers and other devices on your local network."),
    ("baloo_file", "Indexes your files for KDE search. Busy after many files change."),
    ("bluetoothd", "Manages Bluetooth devices such as keyboards, mice and headphones."),
    ("cinnamon", "The Cinnamon desktop: panel, menu and window management."),
    ("colord", "Manages colour profiles for screens and printers."),
    ("containerd", "Runs containers, often on behalf of Docker or Kubernetes."),
    ("containerd-shim-runc-v2", "Looks after one running container."),
    ("cron", "Runs tasks on a schedule."),
    ("crond", "Runs tasks on a schedule."),
    ("cups-browsed", "Finds printers shared on your network."),
    ("cupsd", "Manages printing and the print queue."),
    ("dash", "A small command shell, often running system scripts."),
    ("dbus-broker", "Passes messages between programs and system services."),
    ("dbus-daemon", "Passes messages between programs and system services."),
    ("dockerd", "The Docker service, which runs containers."),
    ("evolution-data-server", "Stores calendars and contacts for your desktop."),
    ("fcitx5", "Handles typing in other languages and scripts."),
    ("firewalld", "Manages the firewall."),
    ("fish", "A command shell that runs the commands you type."),
    ("flatpak-session-helper", "Helps sandboxed Flatpak apps talk to the rest of the system."),
    ("fwupd", "Checks for and installs firmware updates for your hardware."),
    ("gdm", "Shows the sign-in screen and starts your desktop session."),
    ("gdm3", "Shows the sign-in screen and starts your desktop session."),
    ("gnome-keyring-daemon", "Stores your saved passwords and keys."),
    ("gnome-session-binary", "Starts and looks after your GNOME session."),
    ("gnome-settings-daemon", "Applies GNOME settings such as keys, power and theme."),
    ("gnome-shell", "The GNOME desktop: top bar, overview and window management."),
    ("gnome-software", "The GNOME app store, which also checks for updates."),
    ("gnome-terminal-server", "Runs your GNOME Terminal windows."),
    ("gpg-agent", "Keeps your unlocked encryption keys ready to use."),
    ("gvfs-udisks2-volume-monitor", "Tells the file manager when drives are plugged in."),
    ("gvfsd", "Lets file managers browse the trash, phones and network folders."),
    ("gvfsd-fuse", "Makes network and phone folders visible to every app."),
    ("ibus-daemon", "Handles typing in other languages and scripts."),
    ("irqbalance", "Spreads hardware interrupts across processor cores."),
    ("iwd", "Connects to Wi-Fi networks and handles their passwords."),
    ("kded5", "Runs small KDE background services."),
    ("kded6", "Runs small KDE background services."),
    ("krunner", "KDE's search and launch box."),
    ("kthreadd", "The parent of the threads the Linux kernel runs for itself."),
    ("kwin_wayland", "KDE's window manager, which draws your windows on Wayland."),
    ("kwin_x11", "KDE's window manager, which draws and arranges your windows."),
    ("lightdm", "Shows the sign-in screen and starts your desktop session."),
    ("localsearch-3", "Indexes your files for GNOME search. Busy after many files change."),
    ("mutter", "GNOME's window manager, which draws and arranges windows."),
    ("packagekitd", "Installs and updates software on behalf of app stores."),
    ("pipewire", "Handles sound and video streams, including screen sharing."),
    ("pipewire-pulse", "Lets apps made for PulseAudio play sound through PipeWire."),
    ("plasmashell", "The KDE Plasma desktop: panels, launcher and widgets."),
    ("podman", "Runs apps in containers."),
    ("polkitd", "Decides which actions need your password."),
    ("power-profiles-daemon", "Switches between power saving and performance modes."),
    ("pulseaudio", "Handles sound going in and out of your computer."),
    ("rsyslogd", "Writes system messages to log files."),
    ("rtkit-daemon", "Lets sound programs run with real-time priority, safely."),
    ("sddm", "Shows the sign-in screen and starts your desktop session."),
    ("sh", "A basic command shell, often running a script."),
    ("snapd", "Installs, updates and runs snap packages."),
    ("ssh-agent", "Keeps your unlocked SSH keys ready to use."),
    ("sshd", "Lets other computers sign in to this one securely."),
    ("sudo", "Runs a command with administrator rights."),
    ("systemd", "The first process to start. It launches and looks after services."),
    ("systemd-journald", "Collects the log messages written by programs and the system."),
    ("systemd-logind", "Keeps track of who is signed in, and handles sleep and power buttons."),
    ("systemd-networkd", "Sets up network connections."),
    ("systemd-oomd", "Stops programs when memory runs critically low, to keep the system usable."),
    ("systemd-resolved", "Looks up website names to find their network addresses."),
    ("systemd-timesyncd", "Keeps the clock accurate over the network."),
    ("systemd-udevd", "Sets up hardware as it is plugged in."),
    ("systemd-userdbd", "Looks up user accounts for other programs."),
    ("thermald", "Watches temperatures and slows the processor if it gets too hot."),
    ("tracker-miner-fs-3", "Indexes your files for GNOME search. Busy after many files change."),
    ("udisksd", "Manages disks and USB drives."),
    ("unattended-upgrade", "Installs security updates in the background."),
    ("upowerd", "Reports battery and power status."),
    ("wireplumber", "Decides where PipeWire sends sound and video."),
    ("wpa_supplicant", "Connects to Wi-Fi networks and handles their passwords."),
    ("xdg-desktop-portal", "Lets sandboxed apps ask to open files, share the screen and more."),
    ("xdg-document-portal", "Gives sandboxed apps access to the files you pick."),
    ("xdg-permission-store", "Remembers the permissions you gave sandboxed apps."),
    ("xfce4-panel", "The panel of the Xfce desktop."),
    ("xfwm4", "Xfce's window manager, which arranges your windows."),
    ("zsh", "A command shell that runs the commands and scripts you give it."),
];

#[cfg(test)]
mod tests {
    use super::*;

    const TABLES: [&[(&str, &str)]; 4] = [SHARED, MACOS, WINDOWS, LINUX];

    #[test]
    fn tables_are_sorted_and_unique() {
        for table in TABLES {
            for pair in table.windows(2) {
                assert!(pair[0].0 < pair[1].0, "out of order: {} then {}", pair[0].0, pair[1].0);
            }
        }
    }

    #[test]
    fn windows_names_are_stored_in_lower_case_without_exe() {
        for (name, _) in WINDOWS {
            assert_eq!(*name, name.to_ascii_lowercase());
            assert!(!name.ends_with(".exe"), "{name}");
        }
    }

    #[test]
    fn descriptions_are_short_sentences() {
        let helpers = [RENDERER_HELPER, GPU_HELPER, PLUGIN_HELPER, HELPER];
        for text in TABLES.iter().copied().flatten().map(|&(_, text)| text).chain(helpers) {
            assert!(text.chars().count() < 90, "too long: {text}");
            assert!(text.ends_with('.'), "no full stop: {text}");
        }
    }

    #[test]
    fn finds_names_and_helper_families() {
        assert!(macos("WindowServer").is_some());
        assert!(macos("zsh").is_some());
        assert!(macos("python3").is_some());
        assert_eq!(describe("Google Chrome Helper (Renderer)"), Some(RENDERER_HELPER));
        assert_eq!(describe("Slack Helper (GPU)"), Some(GPU_HELPER));
        assert_eq!(describe("Code Helper (Plugin)"), Some(PLUGIN_HELPER));
        assert_eq!(describe("Discord Helper"), Some(HELPER));
        assert_ne!(macos("AirPlayXPCHelper"), Some(HELPER));
        assert_eq!(describe("no-such-process"), None);
    }

    #[test]
    fn windows_ignores_case_and_exe() {
        let expected = windows("svchost");
        assert!(expected.is_some());
        assert_eq!(windows("svchost.exe"), expected);
        assert_eq!(windows("SvcHost.EXE"), expected);
        assert!(windows("MsMpEng.exe").is_some());
        assert!(windows("Memory Compression").is_some());
        assert!(windows("Registry").is_some());
        assert!(windows("node.exe").is_some());
        assert_eq!(windows("launchd"), None);
    }

    #[test]
    fn linux_finds_names_cut_short_by_the_kernel() {
        assert_eq!(linux("systemd-journal"), linux("systemd-journald"));
        assert!(linux("systemd-journal").is_some());
        assert!(linux("gnome-shell").is_some());
        assert!(linux("bash").is_some());
        // Only a name exactly as long as the kernel allows is completed.
        assert_eq!(linux("systemd-"), None);
        assert_eq!(linux("svchost"), None);
    }
}
