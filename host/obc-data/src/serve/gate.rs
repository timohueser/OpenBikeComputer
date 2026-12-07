//! A fair share of a service for each client: [`Gate`].

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::Instant;

/// The requests of one client that may wait for a service; one more is over its limit. Chosen: the
/// compare screen of the web planner sends a search for each night of two routes at once, so two
/// routes of two weeks stay under it while search is busy.
pub const QUEUE: usize = 16;

/// How long the work of a request counts for its client after the request ends.
pub const MEMORY: Duration = Duration::from_secs(60);

/// Who sends a request: an IPv4 address, or the `/64` network of an IPv6 address, which one
/// subscriber gets whole.
pub fn client(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6((u128::from(v6) & !((1 << 64) - 1)).into()),
        },
        v4 => v4,
    }
}

/// At most `slots` requests at once in a service, and at most `shapes` shape requests among them. A
/// request beyond them waits in the queue of its client. Each slot that frees goes to the first
/// request that may take it of the waiting client whose requests held slots for the shortest time:
/// those that ended in the last [`MEMORY`] and those that still run. Between equals, it goes to the
/// one that waits longest. So a client that sends many or heavy requests waits behind the clients
/// that worked less, not they behind it.
pub struct Gate {
    slots: usize,
    shapes: usize,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    running: usize,
    /// The shape requests among the running ones.
    shapes: usize,
    /// The waiting requests of each client, oldest first. No queue is empty.
    waiting: HashMap<IpAddr, VecDeque<Waiter>>,
    /// The work of each client with a request that runs or that ended in the last [`MEMORY`].
    work: HashMap<IpAddr, Work>,
    /// The requests that ended in the last [`MEMORY`], oldest first: when, whose, and how long each
    /// held its slot.
    ended: VecDeque<(Instant, IpAddr, Duration)>,
}

struct Waiter {
    since: Instant,
    shape: bool,
    turn: oneshot::Sender<Permit>,
}

#[derive(Default)]
struct Work {
    /// The slot time of the requests of the client that ended in the last [`MEMORY`].
    ended: Duration,
    /// When each request of the client that holds a slot got it.
    running: Vec<Instant>,
}

/// A slot of a [`Gate`]. It frees the slot when it drops.
pub struct Permit {
    gate: Option<Arc<Gate>>,
    client: IpAddr,
    start: Instant,
    shape: bool,
}

impl Gate {
    /// A gate that forgets the work of a request [`MEMORY`] after it ends, also while no request
    /// comes. Call it within a Tokio runtime.
    pub fn new(slots: usize, shapes: usize) -> Arc<Self> {
        let gate = Arc::new(Self { slots: slots.max(1), shapes: shapes.max(1), state: Mutex::default() });
        let weak = Arc::downgrade(&gate);
        tokio::spawn(async move {
            let mut each = tokio::time::interval(Duration::from_secs(1));
            loop {
                each.tick().await;
                let Some(gate) = weak.upgrade() else { return };
                gate.state.lock().unwrap().forget(Instant::now());
            }
        });
        gate
    }

    /// A slot for a request of `client`, a shape request when `shape`, once its turn comes; `None`
    /// when [`QUEUE`] requests of `client` already wait. A request that drops before its turn gives
    /// up its place.
    pub async fn enter(self: &Arc<Self>, client: IpAddr, shape: bool) -> Option<Permit> {
        let turn = {
            let mut state = self.state.lock().unwrap();
            let now = Instant::now();
            // A slot is free only while no waiting request may take it.
            if state.running < self.slots && !(shape && state.shapes == self.shapes) {
                state.admit(client, shape, now);
                return Some(Permit { gate: Some(self.clone()), client, start: now, shape });
            }
            let queue = state.waiting.entry(client).or_default();
            queue.retain(|waiter| !waiter.turn.is_closed());
            if queue.len() >= QUEUE {
                return None;
            }
            let (turn, receiver) = oneshot::channel();
            queue.push_back(Waiter { since: now, shape, turn });
            receiver
        };
        turn.await.ok()
    }

    /// Count the work of the request `permit`, and give its slot to the next waiting request that
    /// may take it, or free it.
    fn leave(self: &Arc<Self>, permit: &Permit) {
        let mut state = self.state.lock().unwrap();
        let now = Instant::now();
        state.end(permit, now);
        state.forget(now);
        let shapes = state.shapes < self.shapes;
        // The lock stays held, so a permit counts before its request can drop it.
        while let Some((client, waiter)) = state.next(now, shapes) {
            let turn = Permit { gate: Some(self.clone()), client, start: now, shape: waiter.shape };
            match waiter.turn.send(turn) {
                Ok(()) => {
                    state.admit(client, waiter.shape, now);
                    return;
                }
                // The request dropped since `next` looked: the slot goes to the next one.
                Err(mut turn) => turn.gate = None,
            }
        }
    }
}

impl State {
    /// Count a request of `client` that takes a slot at `now`.
    fn admit(&mut self, client: IpAddr, shape: bool, now: Instant) {
        self.running += 1;
        self.shapes += usize::from(shape);
        self.work.entry(client).or_default().running.push(now);
    }

    /// Count the request `permit` that held a slot until `now`, and free its slot.
    fn end(&mut self, permit: &Permit, now: Instant) {
        self.running -= 1;
        self.shapes -= usize::from(permit.shape);
        let work = self.work.get_mut(&permit.client).expect("a running request counts for its client");
        let at = work.running.iter().position(|running| *running == permit.start).expect("a running request");
        work.running.swap_remove(at);
        work.ended += now - permit.start;
        self.ended.push_back((now, permit.client, now - permit.start));
    }

    /// Forget the requests that ended [`MEMORY`] before `now`, and each client with no work left.
    fn forget(&mut self, now: Instant) {
        while let Some(&(at, client, held)) = self.ended.front() {
            if now.duration_since(at) < MEMORY {
                break;
            }
            self.ended.pop_front();
            // A client whose work reached zero went already: its other ended requests held no time.
            let Some(work) = self.work.get_mut(&client) else { continue };
            work.ended -= held;
            if work.ended.is_zero() && work.running.is_empty() {
                self.work.remove(&client);
            }
        }
    }

    /// The waiting request whose turn comes at `now`, of those that may take a slot: a shape request
    /// only with `shapes`. It forgets the requests that dropped.
    fn next(&mut self, now: Instant, shapes: bool) -> Option<(IpAddr, Waiter)> {
        self.waiting.retain(|_, queue| {
            queue.retain(|waiter| !waiter.turn.is_closed());
            !queue.is_empty()
        });
        let work = |client: &IpAddr| {
            let Some(work) = self.work.get(client) else { return Duration::ZERO };
            work.ended + work.running.iter().map(|start| now - *start).sum::<Duration>()
        };
        let first = self.waiting.iter().filter_map(|(client, queue)| {
            let at = queue.iter().position(|waiter| shapes || !waiter.shape)?;
            Some((*client, at, (work(client), queue[at].since)))
        });
        let (client, at, _) = first.min_by_key(|(_, _, turn)| *turn)?;
        let queue = self.waiting.get_mut(&client).expect("a waiting client");
        let waiter = queue.remove(at).expect("a waiting request");
        if queue.is_empty() {
            self.waiting.remove(&client);
        }
        Some((client, waiter))
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(gate) = self.gate.take() {
            gate.leave(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn at(last: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, last))
    }

    /// Run `test` on a Tokio runtime whose clock moves only when the test waits.
    fn paused(test: impl std::future::Future<Output = ()>) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
        runtime.block_on(test);
    }

    /// Hold a slot of `gate` for `client` for `held`.
    async fn hold(gate: &Arc<Gate>, client: u8, held: Duration) {
        let _permit = gate.enter(at(client), false).await.unwrap();
        tokio::time::sleep(held).await;
    }

    /// A task that waits for a slot of `gate` for `client`, writes `client` into `order` when it gets
    /// one, and holds it for 2 s.
    async fn wait(gate: &Arc<Gate>, client: u8, order: &Arc<Mutex<Vec<u8>>>) -> tokio::task::JoinHandle<()> {
        let (gate, order) = (gate.clone(), order.clone());
        let task = tokio::spawn(async move {
            let _permit = gate.enter(at(client), false).await.unwrap();
            order.lock().unwrap().push(client);
            tokio::time::sleep(Duration::from_secs(2)).await;
        });
        tokio::task::yield_now().await;
        task
    }

    #[test]
    fn a_free_slot_goes_to_the_client_that_worked_least_in_the_last_minute() {
        paused(async {
            let gate = Gate::new(1, 1);
            hold(&gate, 1, Duration::from_secs(5)).await;
            hold(&gate, 2, Duration::from_secs(1)).await;
            let running = gate.enter(at(4), false).await.unwrap();
            let (order, mut waiting) = (Arc::new(Mutex::new(Vec::new())), Vec::new());
            // Client 1 waits first and longest, with the most work; client 3 has done none.
            for client in [1, 1, 2, 3] {
                waiting.push(wait(&gate, client, &order).await);
            }
            drop(running);
            for task in waiting {
                task.await.unwrap();
            }
            assert_eq!(*order.lock().unwrap(), [3, 2, 1, 1], "the least work first");

            tokio::time::sleep(MEMORY + Duration::from_secs(1)).await;
            let state = gate.state.lock().unwrap();
            assert_eq!((state.running, state.waiting.len(), state.work.len(), state.ended.len()), (0, 0, 0, 0));
        });
    }

    #[test]
    fn work_that_runs_counts_and_a_full_queue_is_over_its_limit() {
        paused(async {
            let gate = Gate::new(2, 2);
            let long = gate.enter(at(1), false).await.unwrap();
            tokio::time::sleep(Duration::from_secs(10)).await;
            let short = gate.enter(at(2), false).await.unwrap();
            let (order, mut waiting) = (Arc::new(Mutex::new(Vec::new())), Vec::new());
            for client in std::iter::repeat_n(1, QUEUE).chain([2]) {
                waiting.push(wait(&gate, client, &order).await);
            }
            assert!(gate.enter(at(1), false).await.is_none(), "client 1 has a full queue");
            let given_up = tokio::spawn({
                let gate = gate.clone();
                async move { gate.enter(at(3), false).await }
            });
            tokio::task::yield_now().await;
            given_up.abort();
            tokio::time::sleep(Duration::from_secs(1)).await;
            drop(short);
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(*order.lock().unwrap(), [2], "client 1 holds a slot for 11 s, client 2 held one for 1 s");
            drop(long);
            for task in waiting {
                task.await.unwrap();
            }
            assert_eq!(order.lock().unwrap().len(), QUEUE + 1);
        });
    }

    #[test]
    fn a_shape_request_waits_for_a_shape_slot_and_lets_other_requests_pass() {
        paused(async {
            let gate = Gate::new(2, 1);
            let shape = gate.enter(at(1), true).await.unwrap();
            let waiting = tokio::spawn({
                let gate = gate.clone();
                async move { gate.enter(at(2), true).await.unwrap() }
            });
            tokio::task::yield_now().await;
            let route = gate.enter(at(3), false).await.expect("a slot is free for a request other than a shape");
            drop(route);
            tokio::task::yield_now().await;
            assert!(!waiting.is_finished(), "one shape request runs at once");
            drop(shape);
            drop(waiting.await.unwrap());
            let state = gate.state.lock().unwrap();
            assert_eq!((state.running, state.shapes, state.waiting.len()), (0, 0, 0));
        });
    }

    #[test]
    fn a_client_is_an_ipv4_address_or_an_ipv6_network() {
        let six = |text: &str| client(text.parse().unwrap());
        assert_eq!(six("2001:db8:1:2:aaaa::1"), six("2001:db8:1:2:bbbb::9"));
        assert_ne!(six("2001:db8:1:2::1"), six("2001:db8:1:3::1"));
        assert_eq!(six("::ffff:192.0.2.7"), at(7));
    }
}
