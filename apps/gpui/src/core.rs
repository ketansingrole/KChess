use kchess_ui::text;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Global};
use kchess_client::{ConnectError, CoreHandle, Embed, Hello, Layout, Mode};
use kchess_contracts::{Capability, HostAsk, HostReply, HostRequest, Level};
use kchess_host::config::{Config, TestSwitches};

pub(crate) use kchess_ui_app::core::*;

pub(crate) struct TestSwitchesGlobal(pub Arc<TestSwitches>);

impl Global for TestSwitchesGlobal {}

pub(crate) struct AppLayout(pub Arc<Layout>);

impl Global for AppLayout {}

pub(crate) fn layout(cx: &App) -> Arc<Layout> {
    Arc::clone(&cx.global::<AppLayout>().0)
}

pub(crate) fn test_switches(cx: &App) -> Option<&TestSwitches> {
    cx.try_global::<TestSwitchesGlobal>().map(|test| &*test.0)
}

fn refusal(error: &ConnectError) -> String {
    let ConnectError::Refused {
        clients, message, ..
    } = error
    else {
        return in_words(error);
    };
    let ours = kchess_client::protocol::release();
    let Some(other) = clients.first() else {
        return text::said(message);
    };
    let app = match other.kind.as_str() {
        "gpui" => "GPUI",
        kind => kind,
    };
    if kchess_delta::Version::parse(&other.release) > kchess_delta::Version::parse(&ours) {
        text::app::kchess_is_open_on_this_profile(&other.release, app, &other.release)
    } else {
        text::app::kchess_is_open_on_this_profile_2(&other.release, app, &ours)
    }
}

fn in_words(error: &ConnectError) -> String {
    match error {
        ConnectError::NotRunning => {
            text::said(&kchess_contracts::said::NO_KCHESS_CORE_RUNS_FOR_THIS_PROFILE)
        }
        ConnectError::Refused { message, .. } => text::said(message),
        ConnectError::Failed(said) => text::said(said),
    }
}

#[cfg(any(test, feature = "embedded-core"))]
fn embed() -> Embed {
    kchess_service::embed()
}

#[cfg(not(any(test, feature = "embedded-core")))]
fn embed() -> Embed {
    Arc::new(|_| Err(no_service()))
}

const EMBEDS: bool = cfg!(any(test, feature = "embedded-core"));

fn mode(layout: Result<Mode, String>, service_beside: bool, embeds: bool) -> Result<Mode, String> {
    match layout? {
        Mode::Embedded if !embeds && service_beside => Err(NOT_EMBEDDED.into()),
        Mode::Embedded if !embeds => Err(no_service()),
        mode => Ok(mode),
    }
}

const NOT_EMBEDDED: kchess_ui::text::Message = text::app::KCHESS_CORE_MODE_EMBEDDED_NEEDS_A;

fn no_service() -> String {
    if kchess_host::dev_overrides() {
        text::app::THE_KCHESS_CORE_SERVICE_IS_MISSING.into()
    } else {
        text::app::THE_KCHESS_CORE_SERVICE_IS_MISSING_2.into()
    }
}

fn open(config: Config, mode: Mode) -> Result<(CoreBridge, kchess_client::Events), String> {
    let runtime =
        kchess_client::core_runtime().map_err(|e| text::app::the_core_could_not_start(&e))?;
    let options = kchess_client::Options {
        config,
        hello: Hello {
            kind: "gpui".into(),
            capabilities: vec![Capability::Browser, Capability::Focus],
        },
        mode,
        embed: embed(),
        reconnect: true,
        log: Arc::new(crate::log::write),
        answer: None,
    };
    let (handle, events) = runtime
        .block_on(CoreHandle::open(options))
        .map_err(|error| refusal(&error))?;
    Ok((CoreBridge::new(runtime, handle), events))
}

pub(crate) struct Opened {
    bridge: CoreBridge,
    receiver: kchess_client::Events,
    test: Option<Arc<TestSwitches>>,
}

pub(crate) fn open_profile(layout: &Layout, data_dir: PathBuf) -> Result<Opened, String> {
    let config = layout.config(&data_dir, true);
    let test = config.test.clone().map(Arc::new);
    let mode = mode(
        layout.mode(false),
        layout.service_binary().is_some(),
        EMBEDS,
    )?;
    if matches!(mode, Mode::Service { .. }) {
        kchess_ui_app::crashes::report_panics();
    }
    let (bridge, receiver) = open(config, mode)?;
    Ok(Opened {
        bridge,
        receiver,
        test,
    })
}

#[cfg(test)]
pub(crate) fn start(data_dir: PathBuf, cx: &mut App) -> Result<(), String> {
    install(open_profile(&layout(cx), data_dir)?, cx);
    Ok(())
}

pub(crate) fn install(opened: Opened, cx: &mut App) {
    let Opened {
        bridge,
        receiver,
        test,
    } = opened;
    let mut receiver = bridge.deliver(receiver);
    if let Some(test) = test {
        if let Some(audio) = test.voice_audio.clone() {
            cx.set_global(kchess_ui_board::voice::capture::TestAudio(audio));
        }
        cx.set_global(TestSwitchesGlobal(test));
    }
    let core = AppCore {
        bridge: Arc::new(bridge),
        events: cx.new(|_| CoreEvents),
    };
    let events = core.events.downgrade();
    cx.set_global(core);
    cx.spawn(async move |cx| {
        while let Some(event) = receiver.recv().await {
            if let ClientEvent::Event(CoreEvent::HostRequest(ask)) = event {
                cx.update(|cx| answer_host(ask, cx));
                continue;
            }
            if let ClientEvent::Event(CoreEvent::AlertsOwner(owner)) = &event {
                let owner = owner.connection;
                cx.update(|cx| cx.set_global(AlertsOwnerGlobal(owner)));
            }
            if events.update(cx, |_, cx| cx.emit(event)).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn answer_host(ask: HostAsk, cx: &mut App) {
    let reply = match ask.request {
        HostRequest::OpenExternal(url)
            if test_switches(cx).is_some_and(|test| test.lichess_origin.is_some()) =>
        {
            let line = format!("{url}\n");
            let written = crate::profile::data_dir().and_then(|dir| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("opened-urls.txt"))
                    .and_then(|mut file| std::io::Write::write_all(&mut file, line.as_bytes()))
            });
            match written {
                Ok(()) => HostReply::done(),
                Err(cause) => HostReply::Error(cause.to_string()),
            }
        }
        HostRequest::OpenExternal(url) if kchess_host::opens_in_browser(&url) => {
            cx.open_url(&url);
            HostReply::done()
        }
        HostRequest::OpenExternal(_) => HostReply::Error(kchess_host::NOT_A_WEB_PAGE.into()),
        HostRequest::Focus => {
            crate::background::show_window(None, cx);
            HostReply::done()
        }
        request => HostReply::Error(text::app::unknown_host_capability(request.kind())),
    };
    let delivery = cx.global::<AppCore>().bridge.reply(ask.id, reply);
    cx.background_executor()
        .spawn(async move {
            if let Err(cause) = delivery.await {
                crate::log::write(
                    Level::Debug,
                    "native-core",
                    &format!("Host reply was not delivered: {}", cause.message),
                );
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_that_embeds_no_core_says_the_service_is_missing() {
        let service = || {
            Ok(Mode::Service {
                binary: PathBuf::from("kchess-service"),
            })
        };
        assert!(matches!(
            mode(service(), true, false),
            Ok(Mode::Service { .. })
        ));
        assert!(matches!(
            mode(service(), true, true),
            Ok(Mode::Service { .. })
        ));
        assert!(matches!(
            mode(Ok(Mode::Embedded), false, true),
            Ok(Mode::Embedded)
        ));
        assert_eq!(
            mode(Ok(Mode::Embedded), false, false).err(),
            Some(no_service())
        );
        assert_eq!(
            mode(
                Err("The KChess core service is missing".into()),
                false,
                false
            )
            .err(),
            Some("The KChess core service is missing".into())
        );
    }
}
