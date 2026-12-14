use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

use kchess_contracts::CoreEvent;
use kchess_contracts::types::{NetworkState, Revised};

use crate::host::Host;

pub const SOONEST: Duration = Duration::from_secs(5);
pub const LATEST: Duration = Duration::from_secs(60);

const NOTHING_HEARD: u8 = 0;
const ANSWERED: u8 = 1;
const UNREACHED: u8 = 2;

pub struct Connectivity {
    online: tokio::sync::watch::Sender<bool>,
    revision: AtomicU64,
    pinned: bool,
    heard: AtomicU8,
    watching: AtomicBool,
    wake: tokio::sync::Notify,
    route_out: fn() -> bool,
    answered_at: std::sync::Mutex<Option<tokio::time::Instant>>,
}

pub fn route_out() -> bool {
    use std::net::UdpSocket;
    let routed = |local: &str, remote: &str| {
        UdpSocket::bind(local)
            .and_then(|socket| socket.connect(remote))
            .is_ok()
    };
    routed("0.0.0.0:0", "192.0.2.1:9") || routed("[::]:0", "[2001:db8::1]:9")
}

impl Connectivity {
    pub fn new() -> Arc<Connectivity> {
        Connectivity::looking_with(route_out)
    }

    pub fn pinned_online() -> Arc<Connectivity> {
        Arc::new(Connectivity {
            online: tokio::sync::watch::Sender::new(true),
            revision: AtomicU64::new(0),
            pinned: true,
            heard: AtomicU8::new(NOTHING_HEARD),
            watching: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
            route_out: || true,
            answered_at: std::sync::Mutex::new(None),
        })
    }

    pub fn looking_with(route_out: fn() -> bool) -> Arc<Connectivity> {
        Arc::new(Connectivity {
            online: tokio::sync::watch::Sender::new(route_out()),
            revision: AtomicU64::new(0),
            pinned: false,
            heard: AtomicU8::new(NOTHING_HEARD),
            watching: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
            route_out,
            answered_at: std::sync::Mutex::new(None),
        })
    }

    pub fn state(&self) -> NetworkState {
        NetworkState {
            online: *self.online.borrow(),
        }
    }

    pub fn revised(&self) -> Revised<NetworkState> {
        let online = self.online.borrow();
        Revised {
            revision: self.revision.load(Ordering::SeqCst),
            value: NetworkState { online: *online },
        }
    }

    pub fn back_online(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut changes = self.online.subscribe();
        async move {
            while changes.changed().await.is_ok() {
                if *changes.borrow_and_update() {
                    return;
                }
            }
            std::future::pending().await
        }
    }

    pub fn answered(&self) {
        if self.pinned {
            return;
        }
        *crate::tasks::lock(&self.answered_at) = Some(tokio::time::Instant::now());
        if !*self.online.borrow() {
            self.heard.store(ANSWERED, Ordering::SeqCst);
            self.wake.notify_one();
        }
    }

    pub fn unreached(&self) {
        if !self.pinned && *self.online.borrow() {
            self.heard.store(UNREACHED, Ordering::SeqCst);
            self.wake.notify_one();
        }
    }

    pub fn watch(self: &Arc<Self>, host: Arc<dyn Host>) {
        if self.pinned || self.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = Arc::clone(self);
        crate::tasks::spawn(async move { this.watched(&*host).await });
    }

    async fn watched(&self, host: &dyn Host) {
        let mut wait = SOONEST;
        loop {
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = self.wake.notified() => {}
            }
            wait = self.look(host, wait);
        }
    }

    fn answered_lately(&self) -> bool {
        crate::tasks::lock(&self.answered_at).is_some_and(|at| at.elapsed() < LATEST)
    }

    fn look(&self, host: &dyn Host, waited: Duration) -> Duration {
        let online = match self.heard.swap(NOTHING_HEARD, Ordering::SeqCst) {
            ANSWERED => true,
            UNREACHED => (self.route_out)(),
            _ => self.answered_lately() || (self.route_out)(),
        };
        let mut revised = None;
        self.online.send_if_modified(|was| {
            let changed = *was != online;
            *was = online;
            if changed {
                revised = Some(self.revision.fetch_add(1, Ordering::SeqCst) + 1);
            }
            changed
        });
        if let Some(revision) = revised {
            let value = NetworkState { online };
            host.emit(CoreEvent::Network(value));
            host.emit(CoreEvent::NetworkRevised(Revised { revision, value }));
            return SOONEST;
        }
        if online {
            (waited * 2).min(LATEST)
        } else {
            SOONEST
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use serde_json::json;

    use super::{Connectivity, LATEST, SOONEST};
    use crate::test_host::TestHost;

    async fn settle() {
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }

    async fn pass(time: Duration) {
        for _ in 0..time.as_secs() {
            tokio::time::advance(Duration::from_secs(1)).await;
            settle().await;
        }
    }

    fn changes(host: &TestHost) -> Vec<serde_json::Value> {
        host.named("network:changed")
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_that_finds_no_way_out_is_looked_into_at_once_and_an_answer_ends_it() {
        static ROUTE: AtomicBool = AtomicBool::new(true);
        let connectivity = Connectivity::looking_with(|| ROUTE.load(Ordering::SeqCst));
        let host = TestHost::new();
        connectivity.watch(host.clone());
        settle().await;
        ROUTE.store(false, Ordering::SeqCst);
        connectivity.unreached();
        settle().await;
        assert_eq!(changes(&host), [json!({ "online": false })]);
        assert!(!connectivity.state().online);
        ROUTE.store(true, Ordering::SeqCst);
        connectivity.answered();
        settle().await;
        assert_eq!(
            changes(&host),
            [json!({ "online": false }), json!({ "online": true })]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn each_change_is_numbered_and_a_snapshot_carries_its_number() {
        static ROUTE: AtomicBool = AtomicBool::new(true);
        let connectivity = Connectivity::looking_with(|| ROUTE.load(Ordering::SeqCst));
        let host = TestHost::new();
        assert_eq!(connectivity.revised().revision, 0);
        connectivity.watch(host.clone());
        settle().await;
        ROUTE.store(false, Ordering::SeqCst);
        connectivity.unreached();
        settle().await;
        let snapshot = connectivity.revised();
        assert_eq!((snapshot.revision, snapshot.value.online), (1, false));
        ROUTE.store(true, Ordering::SeqCst);
        connectivity.answered();
        settle().await;
        assert_eq!(
            host.named("network:revised"),
            [
                json!({ "revision": 1, "value": { "online": false } }),
                json!({ "revision": 2, "value": { "online": true } }),
            ]
        );
        assert_eq!(connectivity.revised().revision, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn the_way_out_is_looked_at_less_often_while_nothing_changes() {
        static LOOKS: AtomicUsize = AtomicUsize::new(0);
        let connectivity = Connectivity::looking_with(|| {
            LOOKS.fetch_add(1, Ordering::SeqCst);
            true
        });
        let host = TestHost::new();
        connectivity.watch(host.clone());
        settle().await;
        let mut wait = SOONEST;
        for looked in 2..8 {
            tokio::time::advance(wait).await;
            settle().await;
            assert_eq!(LOOKS.load(Ordering::SeqCst), looked);
            wait = (wait * 2).min(LATEST);
        }
        assert_eq!(wait, LATEST);
        assert!(changes(&host).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_outweighs_a_machine_that_shows_no_way_out() {
        let connectivity = Connectivity::looking_with(|| false);
        let host = TestHost::new();
        connectivity.watch(host.clone());
        connectivity.answered();
        settle().await;
        assert_eq!(changes(&host), [json!({ "online": true })]);
        pass(LATEST - SOONEST).await;
        assert_eq!(changes(&host), [json!({ "online": true })]);
        pass(LATEST).await;
        assert_eq!(
            changes(&host),
            [json!({ "online": true }), json!({ "online": false })]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn back_online_waits_for_the_network_to_return_from_being_down() {
        static ROUTE: AtomicBool = AtomicBool::new(true);
        let connectivity = Connectivity::looking_with(|| ROUTE.load(Ordering::SeqCst));
        let host = TestHost::new();
        connectivity.watch(host.clone());
        let returned = Arc::new(AtomicBool::new(false));
        let waiting = connectivity.back_online();
        tokio::spawn({
            let returned = Arc::clone(&returned);
            async move {
                waiting.await;
                returned.store(true, Ordering::SeqCst);
            }
        });
        pass(LATEST).await;
        assert!(!returned.load(Ordering::SeqCst), "it was online all along");
        ROUTE.store(false, Ordering::SeqCst);
        connectivity.unreached();
        settle().await;
        assert!(!returned.load(Ordering::SeqCst));
        ROUTE.store(true, Ordering::SeqCst);
        connectivity.answered();
        settle().await;
        assert!(returned.load(Ordering::SeqCst));
    }

    struct Answers;

    impl crate::net::Transport for Answers {
        fn execute(&self, request: reqwest::Request) -> crate::net::Answer {
            let url = request.url().clone();
            Box::pin(
                async move { crate::net::answer(url, 200, &[], futures_util::stream::empty()) },
            )
        }
    }

    #[tokio::test]
    async fn the_cores_requests_tell_whether_it_is_online() {
        static ROUTE: AtomicBool = AtomicBool::new(true);
        let connectivity = Connectivity::looking_with(|| ROUTE.load(Ordering::SeqCst));
        let host = TestHost::new();
        connectivity.watch(host.clone());
        let unreachable = crate::net::Http::build(
            kchess_host::http::client().no_proxy(),
            None,
            None,
            crate::net::Route {
                transport: None,
                connectivity: Some(Arc::clone(&connectivity)),
            },
        )
        .unwrap();
        ROUTE.store(false, Ordering::SeqCst);
        let refused = unreachable.get("http://127.0.0.1:9/").send().await;
        assert!(refused.is_err());
        for _ in 0..100 {
            if !connectivity.state().online {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(changes(&host), [json!({ "online": false })]);
        let answering = crate::net::Http::build(
            kchess_host::http::client(),
            None,
            None,
            crate::net::Route {
                transport: Some(Arc::new(Answers)),
                connectivity: Some(Arc::clone(&connectivity)),
            },
        )
        .unwrap();
        answering.get("https://lichess.org/").send().await.unwrap();
        for _ in 0..100 {
            if connectivity.state().online {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            changes(&host),
            [json!({ "online": false }), json!({ "online": true })]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_test_core_stays_online_whatever_it_hears() {
        let connectivity = Connectivity::pinned_online();
        let host = TestHost::new();
        connectivity.watch(Arc::clone(&host) as Arc<dyn crate::host::Host>);
        connectivity.unreached();
        tokio::time::advance(LATEST).await;
        settle().await;
        assert!(connectivity.state().online);
        assert!(changes(&host).is_empty());
    }
}
