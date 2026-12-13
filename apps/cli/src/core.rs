use std::path::{Path, PathBuf};
use std::sync::Arc;

use kchess_contracts::calls::CoreCall;
use kchess_contracts::{Capability, CoreError, ErrorKind, HostReply, HostRequest, Level};
use kchess_service::{CoreHandle, Hello, Layout};

pub use kchess_contracts::CoreEvent;
pub use kchess_service::{ClientEvent, Events};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Browser {
    Open,
    Print,
}

#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Options {
    pub data_dir: PathBuf,
    pub browser: Browser,
    pub credentials: bool,
    pub embedded: bool,
}

pub struct CoreClient {
    handle: CoreHandle,
}

pub fn default_data_dir() -> PathBuf {
    Layout::current().profile()
}

fn log(level: Level, scope: &str, message: &str) {
    if matches!(level, Level::Warn | Level::Error) {
        eprintln!("[{scope}] {}", kchess_host::redact(message));
    }
}

impl CoreClient {
    pub async fn open(options: &Options) -> Result<(CoreClient, Events), String> {
        std::fs::create_dir_all(&options.data_dir)
            .map_err(|cause| format!("The profile folder is unavailable: {cause}"))?;
        let layout = Layout::current();
        let mode = layout.mode(options.embedded)?;
        let browser = options.browser;
        let (handle, events) = CoreHandle::open(kchess_service::Options {
            config: layout.config(&options.data_dir, options.credentials),
            hello: Hello {
                kind: "cli".into(),
                capabilities: vec![Capability::Browser],
            },
            mode,
            embed: kchess_service::embed(),
            reconnect: false,
            log: Arc::new(log),
            answer: Some(Arc::new(move |request| {
                answer(request, browser, open_browser)
            })),
        })
        .await
        .map_err(|error| error.to_string())?;
        Ok((CoreClient { handle }, events))
    }

    #[expect(
        clippy::disallowed_types,
        reason = "`call` takes any method: its arguments and answer are JSON passed through"
    )]
    pub async fn call_by_name(
        &self,
        method: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        self.handle
            .call(method, args)
            .await
            .map_err(|cause| told(&cause))
    }

    pub async fn request<C: CoreCall>(&self, call: C) -> Result<C::Answer, String> {
        self.handle
            .request(call)
            .await
            .map_err(|cause| told(&cause))
    }

    pub async fn close(&self) {
        self.handle.close().await;
    }
}

fn told(error: &CoreError) -> String {
    told_with(error, log)
}

fn told_with(error: &CoreError, log: impl Fn(Level, &str, &str)) -> String {
    if error.detail.is_some() {
        log(Level::Warn, "core", &format!("{error:#}"));
    }
    let fix = match error.kind {
        Some(ErrorKind::Login) => "From the command line: `kchess-cli login`.",
        Some(ErrorKind::NoEngine) => "From the command line: --engine <path>.",
        _ => return error.message.clone(),
    };
    format!("{} {fix}", error.message)
}

fn answer(
    request: HostRequest,
    browser: Browser,
    open: impl FnOnce(&str) -> std::io::Result<()>,
) -> HostReply {
    match request {
        HostRequest::OpenExternal(url) if kchess_host::opens_in_browser(&url) => {
            if browser == Browser::Open && open(&url).is_ok() {
                eprintln!("Opened {url}");
            } else {
                eprintln!("Open this page to continue: {url}");
            }
            HostReply::done()
        }
        HostRequest::OpenExternal(_) => HostReply::Error(kchess_host::NOT_A_WEB_PAGE.into()),
        request => HostReply::Error(format!(
            "The command line cannot answer {}.",
            request.kind()
        )),
    }
}

fn open_browser(url: &str) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut command = std::process::Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        std::process::Command::new("xdg-open")
    };
    command
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

pub fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_pages_open_and_only_when_asked() {
        let page = || HostRequest::OpenExternal("https://lichess.org/".into());
        let opened = std::cell::RefCell::new(Vec::new());
        let open = |url: &str| {
            opened.borrow_mut().push(url.to_string());
            Ok(())
        };
        assert_eq!(answer(page(), Browser::Print, open), HostReply::done());
        assert!(opened.borrow().is_empty());
        assert_eq!(answer(page(), Browser::Open, open), HostReply::done());
        assert_eq!(*opened.borrow(), ["https://lichess.org/"]);
        let file = HostRequest::OpenExternal("file:///etc/passwd".into());
        assert_eq!(
            answer(file, Browser::Open, open),
            HostReply::Error("Only web addresses open in the browser.".into())
        );
        assert_eq!(opened.borrow().len(), 1);
        assert_eq!(
            answer(HostRequest::Focus, Browser::Open, open),
            HostReply::Error("The command line cannot answer focus.".into())
        );
    }
}
