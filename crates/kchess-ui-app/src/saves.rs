use std::time::Duration;

use gpui_kit::AsyncApp;
use kchess_contracts::CoreError;
use kchess_contracts::calls::CoreCall;

use crate::core::AppCore;

pub const RESENT_AFTER: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
];

pub fn key() -> String {
    use std::hash::{BuildHasher as _, Hasher as _};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    format!("{:016x}-{:08x}", hasher.finish(), std::process::id())
}

pub async fn resent_until_answered<C>(
    core: &AppCore,
    cx: &AsyncApp,
    call: impl Fn() -> C,
) -> Result<C::Answer, CoreError>
where
    C: CoreCall + Send + 'static,
    C::Answer: Send,
{
    let mut answer = core.request(call()).await;
    for wait in RESENT_AFTER {
        if !answer.as_ref().is_err_and(CoreError::may_have_been_done) {
            break;
        }
        cx.background_executor().timer(wait).await;
        answer = core.request(call()).await;
    }
    answer
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui_kit::{AppContext as _, TestAppContext};
    use kchess_contracts::CoreError;
    use kchess_contracts::calls;
    use kchess_contracts::error::ErrorKind;
    use kchess_contracts::types::{Keyed, RunKind, RunSaved, RunSummary};

    use crate::runs::{Records, input};

    fn saved() -> RunSaved {
        RunSaved {
            summary: RunSummary {
                kind: RunKind::Storm,
                best: Keyed::default(),
                recent: Vec::new(),
                total: 1,
            },
            is_best: true,
        }
    }

    struct Holder {
        records: Records,
        ended: Option<bool>,
    }

    #[gpui_kit::test]
    fn a_save_cut_off_is_sent_again_under_the_same_key(cx: &mut TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        let sent = Arc::new(Mutex::new(0));
        let tries = Arc::clone(&sent);
        script.on::<calls::SaveRun>(move |_| {
            let mut tries = tries.lock().expect("unpoisoned");
            *tries += 1;
            if *tries == 1 {
                Err(CoreError::new(kchess_contracts::said::READ).with_kind(ErrorKind::Offline))
            } else {
                Ok(saved())
            }
        });
        let holder = cx.update(|cx| {
            cx.new(|_| Holder {
                records: Records::default(),
                ended: None,
            })
        });
        holder.update(cx, |holder, cx| {
            holder.records.save(
                input(RunKind::Storm, "", 21.0, []),
                "storm",
                |holder: &mut Holder| &mut holder.records,
                |holder, answer, _| holder.ended = Some(answer.is_ok()),
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(holder.read_with(cx, |holder, _| holder.ended), None);
        cx.executor().advance_clock(super::RESENT_AFTER[0]);
        cx.run_until_parked();
        assert_eq!(holder.read_with(cx, |holder, _| holder.ended), Some(true));
        let keys: Vec<_> = script
            .calls::<calls::SaveRun>()
            .iter()
            .map(|args| args[0]["key"].clone())
            .collect();
        assert_eq!(keys.len(), 2);
        assert!(keys[0].is_string());
        assert_eq!(keys[0], keys[1]);
    }

    #[gpui_kit::test]
    fn a_save_refused_outright_is_not_sent_again(cx: &mut TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script.fail::<calls::SaveRun>("refused");
        let holder = cx.update(|cx| {
            cx.new(|_| Holder {
                records: Records::default(),
                ended: None,
            })
        });
        holder.update(cx, |holder, cx| {
            holder.records.save(
                input(RunKind::Storm, "", 21.0, []),
                "storm",
                |holder: &mut Holder| &mut holder.records,
                |holder, answer, _| holder.ended = Some(answer.is_ok()),
                cx,
            );
        });
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(60));
        cx.run_until_parked();
        assert_eq!(holder.read_with(cx, |holder, _| holder.ended), Some(false));
        assert_eq!(script.count::<calls::SaveRun>(), 1);
    }

    #[test]
    fn keys_differ_and_are_what_the_core_accepts() {
        let (one, two) = (super::key(), super::key());
        assert_ne!(one, two);
        assert!(one.len() <= 64);
        assert!(
            one.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        );
    }
}
