//! Plain-language descriptions of common macOS processes.

/// What the process called `name` does, if it is one we know.
pub fn describe(name: &str) -> Option<&'static str> {
    match PROCESSES.binary_search_by_key(&name, |&(known, _)| known) {
        Ok(index) => Some(PROCESSES[index].1),
        Err(_) => describe_helper(name),
    }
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

/// Sorted by name (byte order) so it can be binary searched.
const PROCESSES: &[(&str, &str)] = &[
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
    ("bash", "A command shell that runs the commands and scripts you give it."),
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
    ("node", "Runs JavaScript programs, often developer tools or local servers."),
    ("nsurlsessiond", "Downloads and uploads files in the background for apps."),
    ("opendirectoryd", "Looks up user accounts and checks passwords."),
    ("photoanalysisd", "Recognises people and scenes in Photos, usually while your Mac is idle."),
    ("photolibraryd", "Manages your Photos library and its syncing."),
    ("powerd", "Manages power, battery and sleep."),
    ("python3", "Runs a Python program or script."),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        assert!(PROCESSES.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn descriptions_are_short_sentences() {
        let helpers = [RENDERER_HELPER, GPU_HELPER, PLUGIN_HELPER, HELPER];
        for text in PROCESSES.iter().map(|&(_, text)| text).chain(helpers) {
            assert!(text.chars().count() < 90, "too long: {text}");
            assert!(text.ends_with('.'), "no full stop: {text}");
        }
    }

    #[test]
    fn finds_names_and_helper_families() {
        assert!(describe("WindowServer").is_some());
        assert!(describe("zsh").is_some());
        assert_eq!(describe("Google Chrome Helper (Renderer)"), Some(RENDERER_HELPER));
        assert_eq!(describe("Slack Helper (GPU)"), Some(GPU_HELPER));
        assert_eq!(describe("Code Helper (Plugin)"), Some(PLUGIN_HELPER));
        assert_eq!(describe("Discord Helper"), Some(HELPER));
        assert_ne!(describe("AirPlayXPCHelper"), Some(HELPER));
        assert_eq!(describe("no-such-process"), None);
    }
}
