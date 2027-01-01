//! ApnaDesk: keeps this PC reachable. After a sleep, a screen that was off for long,
//! or another network, the old connection to the ID server is dead, and the normal
//! loop can need a minute or more to notice. This looks every 2 seconds and
//! starts the registration again at once, with the reason in the log.

use hbb_common::{config::Config, log};
use std::{
    net::{IpAddr, UdpSocket},
    time::{Duration, Instant, SystemTime},
};

const LOOK: Duration = Duration::from_secs(2);
/// This thread did not run for so long: the PC slept.
const SLEPT: Duration = Duration::from_secs(20);
/// Registration gets this long by itself.
const PATIENCE: Duration = Duration::from_secs(20);
/// A restart that was asked for must begin within this time.
const HUNG: Duration = Duration::from_secs(90);

#[derive(Debug, PartialEq)]
pub enum Do {
    Nothing,
    Say(String),
    Restart(String),
    /// The registration does not even react to a restart.
    Replace,
}

/// The decisions, without clocks or sockets, so they can be tested.
#[derive(Default)]
pub struct Watch {
    address: Option<IpAddr>,
    started: bool,
    offline: Duration,
    tries: u32,
    next: Duration,
    pending: Duration,
}

impl Watch {
    /// `gap`: since the last call. `address`: this PC's address on the way to the
    /// server. `pending`: a restart was asked for and has not begun.
    pub fn look(&mut self, gap: Duration, address: Option<IpAddr>, online: bool, pending: bool) -> Do {
        let before = std::mem::replace(&mut self.address, address);
        if !std::mem::replace(&mut self.started, true) {
            return Do::Nothing;
        }
        if gap >= SLEPT {
            self.again();
            return Do::Restart(format!("the PC slept for {} s", gap.as_secs()));
        }
        self.pending = if pending { self.pending + gap } else { Duration::ZERO };
        if self.pending >= HUNG {
            self.pending = Duration::ZERO;
            return Do::Replace;
        }
        if before != address {
            return match (before, address) {
                (_, None) => Do::Say("this PC has no network now".into()),
                (None, Some(a)) => {
                    self.again();
                    Do::Restart(format!("the network is back ({a})"))
                }
                (Some(b), Some(a)) => {
                    self.again();
                    Do::Restart(format!("the network changed from {b} to {a}"))
                }
            };
        }
        if online {
            let was = std::mem::take(&mut self.offline);
            self.tries = 0;
            self.next = PATIENCE;
            if was >= PATIENCE {
                return Do::Say(format!("connected again after {} s", was.as_secs()));
            }
            return Do::Nothing;
        }
        self.offline += gap;
        if address.is_none() || self.offline < self.next.max(PATIENCE) {
            return Do::Nothing;
        }
        self.tries += 1;
        self.next = self.offline + PATIENCE * self.tries.min(3);
        Do::Restart(format!(
            "no answer from the ID server for {} s (try {})",
            self.offline.as_secs(),
            self.tries
        ))
    }

    fn again(&mut self) {
        self.offline = Duration::ZERO;
        self.tries = 0;
        self.next = PATIENCE;
    }
}

/// Asks Windows which address it would use. Nothing is sent.
fn address_to(server: &str) -> Option<IpAddr> {
    let host = server.rsplit_once(':').map_or(server, |(h, _)| h);
    // A name would need a lookup, which can block. Any address shows the same route.
    let to = host.parse::<IpAddr>().unwrap_or(IpAddr::from([1, 1, 1, 1]));
    let any = if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(any).ok()?;
    socket.connect((to, 21116)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

pub struct Hooks {
    pub stopped: fn() -> bool,
    pub pending: fn() -> bool,
    pub restart: fn(),
    /// Ends this process so that the service starts a new one.
    pub replace: fn(),
}

pub fn start(hooks: Hooks) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(move || {
            let mut watch = Watch::default();
            let (mut wall, mut mono) = (SystemTime::now(), Instant::now());
            loop {
                std::thread::sleep(LOOK);
                // One of the two clocks can stand still while the PC sleeps. Somebody can
                // also set the time by hand; one restart too many does no harm.
                let gap = wall.elapsed().unwrap_or_default().max(mono.elapsed());
                (wall, mono) = (SystemTime::now(), Instant::now());
                if (hooks.stopped)() {
                    watch = Watch::default();
                    continue;
                }
                let online = hbb_common::config::get_online_state() > 0;
                let address = address_to(&Config::get_rendezvous_server());
                match watch.look(gap, address, online, (hooks.pending)()) {
                    Do::Nothing => {}
                    Do::Say(text) => log::info!("Network watch: {text}"),
                    Do::Restart(why) => {
                        log::warn!("Network watch: connecting again, because {why}");
                        (hooks.restart)();
                    }
                    Do::Replace => {
                        log::error!("Network watch: the connection to the ID server hangs");
                        (hooks.replace)();
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const S2: Duration = Duration::from_secs(2);
    fn ip(n: u8) -> Option<IpAddr> {
        Some(IpAddr::from([192, 168, 1, n]))
    }
    fn restarts(w: &mut Watch, secs: u64, a: Option<IpAddr>, online: bool) -> Vec<u64> {
        (1..=secs / 2).filter(|_| matches!(w.look(S2, a, online, false), Do::Restart(_))).collect::<Vec<_>>()
            .into_iter().map(|n| n * 2).collect()
    }

    #[test]
    fn reacts_to_what_happened() {
        let mut w = Watch::default();
        assert_eq!(restarts(&mut w, 600, ip(5), true), Vec::<u64>::new());
        assert!(matches!(w.look(Duration::from_secs(700), ip(5), true, false), Do::Restart(t) if t.contains("slept for 700 s")));
        assert!(matches!(w.look(S2, None, true, false), Do::Say(_)));
        assert_eq!(restarts(&mut w, 600, None, false), Vec::<u64>::new()); // nothing to do without a network
        assert!(matches!(w.look(S2, ip(5), false, false), Do::Restart(t) if t.contains("is back")));
        assert!(matches!(w.look(S2, ip(9), true, false), Do::Restart(t) if t.contains("changed")));
    }

    #[test]
    fn keeps_trying_but_not_all_the_time() {
        let mut w = Watch::default();
        w.look(S2, ip(5), true, false);
        assert_eq!(restarts(&mut w, 300, ip(5), false), [20, 40, 80, 140, 200, 260]);
        assert!(matches!(w.look(S2, ip(5), true, false), Do::Say(t) if t.contains("connected again")));
        assert_eq!(w.look(S2, ip(5), true, false), Do::Nothing);
    }

    #[test]
    fn replaces_a_loop_that_hangs() {
        let mut w = Watch::default();
        w.look(S2, ip(5), true, true);
        let n = (1..200).find(|_| w.look(S2, ip(5), true, true) == Do::Replace);
        assert_eq!(n, Some(45));
    }
}
