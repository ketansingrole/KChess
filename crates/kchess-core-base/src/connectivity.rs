use std::future::Future;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use kchess_contracts::CoreEvent;
use kchess_contracts::types::{NetworkState, Revised};

use crate::host::Host;

pub const SOONEST: Duration = Duration::from_secs(5);
pub const LATEST: Duration = Duration::from_secs(60);
pub const GLANCE: Duration = Duration::from_secs(2);
pub const NAP: Duration = Duration::from_secs(5);

const NOTHING_HEARD: u8 = 0;
const ANSWERED: u8 = 1;
const UNREACHED: u8 = 2;

const JOINED_SPACING: Duration = Duration::from_secs(15);

const FAMILIES: [(&str, &str); 2] = [("0.0.0.0:0", "192.0.2.1:9"), ("[::]:0", "[2001:db8::1]:9")];

pub struct Connectivity {
    online: tokio::sync::watch::Sender<bool>,
    revision: AtomicU64,
    pinned: bool,
    heard: AtomicU8,
    watching: AtomicBool,
    wake: tokio::sync::Notify,
    around: Surroundings,
    answered_at: std::sync::Mutex<Option<tokio::time::Instant>>,
    seen: std::sync::Mutex<Seen>,
    moves: tokio::sync::watch::Sender<u64>,
    joined: tokio::sync::watch::Sender<Option<tokio::time::Instant>>,
    followers: AtomicUsize,
    followed: tokio::sync::Notify,
}

pub type Addresses = [Option<IpAddr>; 2];

#[derive(Clone, Copy)]
pub struct Surroundings {
    pub route_out: fn() -> bool,
    pub addresses: fn() -> Addresses,
    pub still_ours: fn(IpAddr) -> bool,
    pub slept: fn() -> Duration,
    pub instants_count_sleep: bool,
}

impl Surroundings {
    pub fn real() -> Surroundings {
        Surroundings {
            route_out,
            addresses,
            still_ours: |address| std::net::UdpSocket::bind((address, 0)).is_ok(),
            slept: kchess_host::sleep::slept,
            instants_count_sleep: kchess_host::sleep::INSTANTS_COUNT_SLEEP,
        }
    }

    pub fn unmoving(route_out: fn() -> bool) -> Surroundings {
        Surroundings {
            route_out,
            addresses: || [Some(IpAddr::from([192, 0, 2, 2])), None],
            still_ours: |_| true,
            slept: || Duration::ZERO,
            instants_count_sleep: false,
        }
    }
}

struct Seen {
    addresses: Addresses,
    slept: Duration,
    at: tokio::time::Instant,
    next_within: Duration,
    interrupted: bool,
}

impl Seen {
    fn new(around: &Surroundings) -> Seen {
        Seen {
            addresses: (around.addresses)(),
            slept: (around.slept)(),
            at: tokio::time::Instant::now(),
            next_within: Duration::MAX,
            interrupted: false,
        }
    }

    fn moved(&mut self, around: &Surroundings) -> bool {
        let slept = (around.slept)();
        let late = self.at.elapsed().saturating_sub(self.next_within);
        let asleep = if around.instants_count_sleep {
            late
        } else {
            slept.saturating_sub(self.slept)
        };
        self.slept = slept;
        self.at = tokio::time::Instant::now();
        let addresses = (around.addresses)();
        let cut_off = addresses.iter().all(Option::is_none);
        self.interrupted |= cut_off || asleep > NAP;
        if cut_off {
            return false;
        }
        let elsewhere = self
            .addresses
            .iter()
            .zip(&addresses)
            .filter_map(|(before, now)| before.zip(*now))
            .any(|(before, now)| {
                before != now && !(same_network(before, now) && (around.still_ours)(before))
            });
        for (kept, now) in self.addresses.iter_mut().zip(addresses) {
            *kept = now.or(*kept);
        }
        std::mem::take(&mut self.interrupted) || elsewhere
    }
}

fn same_network(before: IpAddr, now: IpAddr) -> bool {
    match (before, now) {
        (IpAddr::V6(before), IpAddr::V6(now)) => {
            before.to_bits() >> u64::BITS == now.to_bits() >> u64::BITS
        }
        _ => false,
    }
}

fn address_towards((local, remote): (&str, &str)) -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind(local).ok()?;
    socket.connect(remote).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

pub fn addresses() -> Addresses {
    FAMILIES.map(address_towards)
}

pub fn route_out() -> bool {
    FAMILIES
        .into_iter()
        .any(|family| address_towards(family).is_some())
}

pub struct Follower(Arc<Connectivity>);

impl Drop for Follower {
    fn drop(&mut self) {
        self.0.followers.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct Moves {
    changes: tokio::sync::watch::Receiver<u64>,
    not_before: tokio::time::Instant,
    spacing: Duration,
}

impl Moves {
    pub fn of(connectivity: Option<&Connectivity>) -> Moves {
        let changes = match connectivity {
            Some(connectivity) => connectivity.moves.subscribe(),
            None => tokio::sync::watch::channel(0).1,
        };
        Moves {
            changes,
            not_before: tokio::time::Instant::now(),
            spacing: SOONEST,
        }
    }

    pub async fn next(&mut self) {
        if self.changes.clone().changed().await.is_err() {
            return std::future::pending().await;
        }
        tokio::time::sleep_until(self.not_before).await;
        self.changes.mark_unchanged();
        let calm = self.not_before.elapsed() > LATEST;
        self.spacing = if calm {
            SOONEST
        } else {
            (self.spacing * 2).min(LATEST)
        };
        self.not_before = tokio::time::Instant::now() + self.spacing;
    }

    pub fn forget(&mut self) {
        self.changes.mark_unchanged();
    }
}

impl Connectivity {
    pub fn new() -> Arc<Connectivity> {
        Connectivity::looking_at(Surroundings::real())
    }

    pub fn pinned_online() -> Arc<Connectivity> {
        Connectivity::built(Surroundings::unmoving(|| true), true)
    }

    pub fn looking_with(route_out: fn() -> bool) -> Arc<Connectivity> {
        Connectivity::looking_at(Surroundings::unmoving(route_out))
    }

    pub fn looking_at(around: Surroundings) -> Arc<Connectivity> {
        Connectivity::built(around, false)
    }

    fn built(around: Surroundings, pinned: bool) -> Arc<Connectivity> {
        Arc::new(Connectivity {
            online: tokio::sync::watch::Sender::new((around.route_out)()),
            revision: AtomicU64::new(0),
            pinned,
            heard: AtomicU8::new(NOTHING_HEARD),
            watching: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
            answered_at: std::sync::Mutex::new(None),
            seen: std::sync::Mutex::new(Seen::new(&around)),
            around,
            moves: tokio::sync::watch::Sender::new(0),
            joined: tokio::sync::watch::Sender::new(None),
            followers: AtomicUsize::new(0),
            followed: tokio::sync::Notify::new(),
        })
    }

    pub fn moves(&self) -> u64 {
        *self.moves.borrow()
    }

    pub fn glance(&self) -> bool {
        let mut seen = crate::tasks::lock(&self.seen);
        let moved = !self.pinned && seen.moved(&self.around);
        if moved {
            self.moves.send_modify(|moves| *moves += 1);
            self.joined.send_if_modified(|last| {
                let spaced = last.is_none_or(|at| at.elapsed() >= JOINED_SPACING);
                if spaced {
                    *last = Some(tokio::time::Instant::now());
                }
                spaced
            });
        }
        moved
    }

    pub fn follow(self: &Arc<Self>, host: Arc<dyn Host>) -> Follower {
        self.watch(host);
        if self.followers.fetch_add(1, Ordering::SeqCst) == 0 {
            self.followed.notify_one();
        }
        Follower(Arc::clone(self))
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
        let mut joined = self.joined.subscribe();
        async move {
            let returned = async {
                while changes.changed().await.is_ok() {
                    if *changes.borrow_and_update() {
                        return;
                    }
                }
                std::future::pending().await
            };
            tokio::select! {
                () = returned => {}
                Ok(()) = joined.changed() => {}
                else => std::future::pending().await,
            }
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
        let mut looked = tokio::time::Instant::now();
        loop {
            if self.glance() || looked.elapsed() >= wait {
                wait = self.look(host, wait);
                looked = tokio::time::Instant::now();
            }
            let left = wait.saturating_sub(looked.elapsed());
            let step = if self.followers.load(Ordering::SeqCst) > 0 {
                left.min(GLANCE)
            } else {
                left
            };
            crate::tasks::lock(&self.seen).next_within = step;
            tokio::select! {
                () = tokio::time::sleep(step) => {}
                () = self.wake.notified() => {
                    wait = self.look(host, wait);
                    looked = tokio::time::Instant::now();
                }
                () = self.followed.notified() => {}
            }
        }
    }

    fn answered_lately(&self) -> bool {
        crate::tasks::lock(&self.answered_at).is_some_and(|at| at.elapsed() < LATEST)
    }

    fn look(&self, host: &dyn Host, waited: Duration) -> Duration {
        let online = match self.heard.swap(NOTHING_HEARD, Ordering::SeqCst) {
            ANSWERED => true,
            UNREACHED => (self.around.route_out)(),
            _ => self.answered_lately() || (self.around.route_out)(),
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

    use std::sync::atomic::{AtomicU8, AtomicU64};

    use super::{Connectivity, GLANCE, IpAddr, LATEST, Moves, SOONEST, Surroundings};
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

    #[tokio::test(start_paused = true)]
    async fn back_online_also_answers_a_move_to_another_network_but_not_each_of_many() {
        static ADDRESS: AtomicU8 = AtomicU8::new(1);
        let connectivity = Connectivity::looking_at(Surroundings {
            addresses: || {
                let last = ADDRESS.load(Ordering::SeqCst);
                [Some(IpAddr::from([10, 0, 0, last])), None]
            },
            still_ours: |_| false,
            ..Surroundings::unmoving(|| true)
        });
        let mut answered = 0;
        for _ in 0..60 {
            let waiting = connectivity.back_online();
            ADDRESS.fetch_add(1, Ordering::SeqCst);
            assert!(connectivity.glance());
            let woken = tokio::time::timeout(Duration::from_millis(1), waiting).await;
            answered += u32::from(woken.is_ok());
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        assert_eq!(answered, 4);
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

    const HOME: &str = "192.168.1.20";
    const HOME_V6: &str = "2001:db8:1:2::20";

    fn glances(steps: &[(&str, &str, u64)], kept: bool) -> Vec<bool> {
        thread_local! {
            static NOW: std::cell::RefCell<(String, String, u64, bool)> = const {
                std::cell::RefCell::new((String::new(), String::new(), 0, false))
            };
        }
        let shows = |(v4, v6, slept): (&str, &str, u64)| {
            NOW.set((v4.to_string(), v6.to_string(), slept, kept));
        };
        shows((HOME, HOME_V6, 0));
        let connectivity = Connectivity::looking_at(Surroundings {
            route_out: || true,
            addresses: || NOW.with_borrow(|now| [now.0.parse().ok(), now.1.parse().ok()]),
            still_ours: |_| NOW.with_borrow(|now| now.3),
            slept: || NOW.with_borrow(|now| Duration::from_secs(now.2)),
            instants_count_sleep: false,
        });
        steps
            .iter()
            .map(|step| {
                shows(*step);
                connectivity.glance()
            })
            .collect()
    }

    #[tokio::test]
    async fn only_a_lost_address_another_network_an_outage_or_a_sleep_is_a_move() {
        let rotated = "2001:db8:1:2::99";
        let (kept, gone) = (true, false);
        assert_eq!(glances(&[(HOME, HOME_V6, 0)], gone), [false], "nothing");
        assert_eq!(glances(&[("10.8.0.2", HOME_V6, 0)], kept), [true], "a VPN");
        assert_eq!(glances(&[(HOME, rotated, 0)], kept), [false], "privacy");
        assert_eq!(glances(&[(HOME, rotated, 0)], gone), [true], "it is gone");
        assert_eq!(
            glances(&[(HOME, "", 0), (HOME, HOME_V6, 0)], gone),
            [false, false],
            "one family coming and going"
        );
        assert_eq!(
            glances(&[("", "", 0), (HOME, HOME_V6, 0), (HOME, HOME_V6, 0)], kept),
            [false, true, false],
            "an outage is a move once it ends"
        );
        assert_eq!(glances(&[(HOME, HOME_V6, 4)], kept), [false], "a doze");
        assert_eq!(glances(&[(HOME, HOME_V6, 6)], kept), [true], "a sleep");
        assert_eq!(
            glances(&[("", "", 60), (HOME, HOME_V6, 60)], kept),
            [false, true],
            "a sleep the network is slower to wake from"
        );
    }

    #[tokio::test]
    async fn a_computer_started_without_a_network_counts_the_first_one_as_a_move() {
        static ADDRESS: AtomicU8 = AtomicU8::new(0);
        let connectivity = Connectivity::looking_at(Surroundings {
            route_out: || ADDRESS.load(Ordering::SeqCst) > 0,
            addresses: || {
                let last = ADDRESS.load(Ordering::SeqCst);
                [(last > 0).then(|| IpAddr::from([10, 0, 0, last])), None]
            },
            ..Surroundings::unmoving(|| true)
        });
        assert!(!connectivity.state().online);
        assert!(!connectivity.glance() && !connectivity.glance());
        ADDRESS.store(1, Ordering::SeqCst);
        assert!(connectivity.glance());
        assert!(!connectivity.glance());
        assert_eq!(connectivity.moves(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn where_instants_count_sleep_a_glance_far_too_late_is_a_sleep() {
        let connectivity = Connectivity::looking_at(Surroundings {
            instants_count_sleep: true,
            ..Surroundings::unmoving(|| true)
        });
        let host = TestHost::new();
        let _following = connectivity.follow(host.clone());
        settle().await;
        pass(LATEST * 3).await;
        assert_eq!(connectivity.moves(), 0);
        tokio::time::advance(Duration::from_secs(3600)).await;
        settle().await;
        assert_eq!(connectivity.moves(), 1);
        pass(LATEST).await;
        assert_eq!(connectivity.moves(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn the_address_is_looked_at_often_only_while_a_game_is_followed() {
        static LOOKS: AtomicU64 = AtomicU64::new(0);
        let connectivity = Connectivity::looking_at(Surroundings {
            addresses: || {
                LOOKS.fetch_add(1, Ordering::SeqCst);
                [Some(IpAddr::from([192, 0, 2, 2])), None]
            },
            ..Surroundings::unmoving(|| true)
        });
        let host = TestHost::new();
        connectivity.watch(host.clone());
        pass(LATEST * 5).await;
        let looks = || LOOKS.swap(0, Ordering::SeqCst);
        looks();
        pass(LATEST * 5).await;
        assert!(looks() <= 5);
        let following = connectivity.follow(host.clone());
        settle().await;
        looks();
        pass(LATEST).await;
        let often = LATEST.as_secs() / GLANCE.as_secs();
        assert!(looks().abs_diff(often) <= 1);
        drop(following);
        pass(GLANCE).await;
        looks();
        pass(LATEST * 5).await;
        assert!(looks() <= 5);
    }

    #[tokio::test(start_paused = true)]
    async fn moves_close_together_are_heard_of_ever_less_often_but_never_missed() {
        static ADDRESS: AtomicU8 = AtomicU8::new(1);
        let connectivity = Connectivity::looking_at(Surroundings {
            addresses: || {
                [
                    Some(IpAddr::from([10, 0, 0, ADDRESS.load(Ordering::SeqCst)])),
                    None,
                ]
            },
            still_ours: |_| false,
            ..Surroundings::unmoving(|| true)
        });
        let mut moves = Moves::of(Some(&connectivity));
        let began = tokio::time::Instant::now();
        let mover = Arc::clone(&connectivity);
        tokio::spawn(async move {
            for _ in 0..60 {
                ADDRESS.fetch_add(1, Ordering::SeqCst);
                mover.glance();
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
        let mut heard = Vec::new();
        while tokio::time::timeout(LATEST * 3, moves.next()).await.is_ok() {
            heard.push(began.elapsed().as_secs());
        }
        assert_eq!(heard.first(), Some(&0));
        assert!(heard.len() <= 5, "{heard:?}");
        assert!(*heard.last().unwrap() >= 60, "the last is heard: {heard:?}");
    }
}
