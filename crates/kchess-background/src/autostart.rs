use std::io;
use std::path::{Path, PathBuf};

use kchess_host::disk::IoResultExt as _;

#[cfg(windows)]
mod windows_link;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub title: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub bundle_id: Option<String>,
}

const EXTENSION: &str = if cfg!(target_os = "macos") {
    "plist"
} else if cfg!(windows) {
    "lnk"
} else {
    "desktop"
};

pub fn folder() -> Option<PathBuf> {
    let var = |name: &str| kchess_host::env::var_os(name).filter(|value| !value.is_empty());
    if cfg!(target_os = "macos") {
        var("HOME").map(|home| PathBuf::from(home).join("Library/LaunchAgents"))
    } else if cfg!(windows) {
        var("APPDATA").map(|roaming| {
            PathBuf::from(roaming).join(r"Microsoft\Windows\Start Menu\Programs\Startup")
        })
    } else if cfg!(unix) {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|config| config.is_absolute())
            .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|config| config.join("autostart"))
    } else {
        None
    }
}

pub fn file(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.{EXTENSION}"))
}

pub fn installed(folder: &Path, name: &str) -> bool {
    file(folder, name).is_file()
}

pub fn install(folder: &Path, entry: &Entry) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let path = file(folder, &entry.name);
    #[cfg(windows)]
    {
        windows_link::write(&path, entry)
    }
    #[cfg(not(windows))]
    {
        let text = if cfg!(target_os = "macos") {
            launch_agent(entry)
        } else {
            desktop_entry(entry)
        };
        let partial = path.with_extension(format!("{EXTENSION}.partial"));
        std::fs::write(&partial, text)?;
        std::fs::rename(&partial, &path)
    }
}

pub fn remove(folder: &Path, name: &str) -> io::Result<()> {
    std::fs::remove_file(file(folder, name)).ok_if_missing()
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn launch_agent(entry: &Entry) -> String {
    let string = |text: &str| format!("<string>{}</string>", xml(text));
    let mut arguments = vec![string(&entry.program.to_string_lossy())];
    arguments.extend(entry.args.iter().map(|arg| string(arg)));
    let mut plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t{}\n\
         \t<key>ProgramArguments</key>\n\t<array>\n\t\t{}\n\t</array>\n\
         \t<key>RunAtLoad</key>\n\t<true/>\n\
         \t<key>LimitLoadToSessionType</key>\n\t<string>Aqua</string>\n\
         \t<key>ProcessType</key>\n\t<string>Interactive</string>\n",
        string(&entry.name),
        arguments.join("\n\t\t"),
    );
    if let Some(bundle) = &entry.bundle_id {
        plist.push_str(&format!(
            "\t<key>AssociatedBundleIdentifiers</key>\n\t<array>\n\t\t{}\n\t</array>\n",
            string(bundle)
        ));
    }
    if !entry.env.is_empty() {
        plist.push_str("\t<key>EnvironmentVariables</key>\n\t<dict>\n");
        for (name, value) in &entry.env {
            plist.push_str(&format!(
                "\t\t<key>{}</key>\n\t\t{}\n",
                xml(name),
                string(value)
            ));
        }
        plist.push_str("\t</dict>\n");
    }
    plist.push_str("</dict>\n</plist>\n");
    plist
}

fn exec_arg(arg: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`',
    ];
    if !arg.is_empty() && !arg.contains(RESERVED) {
        return arg.to_string();
    }
    let mut quoted = String::from('"');
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

fn entry_value(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

pub fn desktop_entry(entry: &Entry) -> String {
    let mut words: Vec<String> = Vec::new();
    if !entry.env.is_empty() {
        words.push("env".into());
        words.extend(
            entry
                .env
                .iter()
                .map(|(name, value)| exec_arg(&format!("{name}={value}"))),
        );
    }
    words.push(exec_arg(&entry.program.to_string_lossy()));
    words.extend(entry.args.iter().map(|arg| exec_arg(arg)));
    let exec = entry_value(&words.join(" ")).replace('%', "%%");
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={exec}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        entry_value(&entry.title),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        Entry {
            name: "com.kchess.app".into(),
            title: "KChess".into(),
            program: PathBuf::from("/Applications/KChess & Co.app/Contents/MacOS/KChess"),
            args: vec!["--background".into()],
            env: Vec::new(),
            bundle_id: Some("com.kchess.app".into()),
        }
    }

    #[test]
    fn an_entry_is_written_replaced_and_removed() {
        let scratch = tempfile::tempdir().unwrap();
        let folder = scratch.path().join("autostart");
        let other = scratch.path().join("other.txt");
        std::fs::write(&other, "kept").unwrap();
        assert!(!installed(&folder, "com.kchess.app"));
        let mut first = entry();
        first.program = std::env::current_exe().unwrap();
        install(&folder, &first).unwrap();
        assert!(installed(&folder, "com.kchess.app"));
        let mut moved = first.clone();
        moved.args = vec!["--background".into(), "--again".into()];
        install(&folder, &moved).unwrap();
        assert!(installed(&folder, "com.kchess.app"));
        let files: Vec<_> = std::fs::read_dir(&folder).unwrap().collect();
        assert_eq!(files.len(), 1, "{files:?}");
        #[cfg(not(windows))]
        {
            let text = std::fs::read_to_string(file(&folder, "com.kchess.app")).unwrap();
            assert!(text.contains("--again"), "{text}");
        }
        remove(&folder, "com.kchess.app").unwrap();
        assert!(!installed(&folder, "com.kchess.app"));
        remove(&folder, "com.kchess.app").unwrap();
        remove(&scratch.path().join("missing"), "com.kchess.app").unwrap();
        assert_eq!(std::fs::read_to_string(other).unwrap(), "kept");
    }
}
