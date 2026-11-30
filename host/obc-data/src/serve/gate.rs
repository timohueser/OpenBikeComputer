//! A fair share of a service for each client: [`Gate`].

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;

/// The requests of one client that may wait for a service; one more is over its limit. Chosen: the
/// compare screen of the web planner sends a search for each night of two routes at once, so two
/// routes of two weeks stay under it while search is busy.
pub const QUEUE: usize = 16;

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

/// At most `slots` requests at once in a service. A request beyond them waits in the queue of its
/// client, and each slot that frees goes to the next client in turn. So a client that sends many
/// requests waits behind its own, not the others behind it.
pub struct Gate {
    slots: usize,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    running: usize,
    /// The waiting requests of each client. A client is here exactly while it is in `turn`.
    waiting: HashMap<IpAddr, VecDeque<oneshot::Sender<Permit>>>,
    turn: VecDeque<IpAddr>,
}

/// A slot of a [`Gate`]. It frees the slot when it drops.
pub struct Permit(Option<Arc<Gate>>);

impl Gate {
    pub fn new(slots: usize) -> Arc<Self> {
        Arc::new(Self { slots: slots.max(1), state: Mutex::default() })
    }

    /// A slot for a request of `client`, once its turn comes; `None` when [`QUEUE`] requests of
    /// `client` already wait. A request that drops before its turn gives up its place.
    pub async fn enter(self: &Arc<Self>, client: IpAddr) -> Option<Permit> {
        let turn = {
            let mut state = self.state.lock().unwrap();
            let State { running, waiting, turn } = &mut *state;
            if *running < self.slots {
                *running += 1;
                return Some(Permit(Some(self.clone())));
            }
            let queue = waiting.entry(client).or_insert_with(|| {
                turn.push_back(client);
                VecDeque::new()
            });
            queue.retain(|waiter| !waiter.is_closed());
            if queue.len() >= QUEUE {
                return None;
            }
            let (sender, receiver) = oneshot::channel();
            queue.push_back(sender);
            receiver
        };
        turn.await.ok()
    }

    /// Give the slot of a dropped permit to the first waiting request of the next client, or free
    /// it.
    fn leave(self: &Arc<Self>) {
        loop {
            let next = {
                let mut state = self.state.lock().unwrap();
                let State { running, waiting, turn } = &mut *state;
                loop {
                    let Some(client) = turn.pop_front() else {
                        *running -= 1;
                        return;
                    };
                    let queue = waiting.get_mut(&client).expect("a client in turn waits");
                    let next = queue.pop_front();
                    match queue.is_empty() {
                        true => drop(waiting.remove(&client)),
                        false => turn.push_back(client),
                    }
                    if let Some(next) = next {
                        break next;
                    }
                }
            };
            // A request that dropped meanwhile hands the permit back: give it to the next one.
            match next.send(Permit(Some(self.clone()))) {
                Ok(()) => return,
                Err(mut permit) => permit.0 = None,
            }
        }
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(gate) = self.0.take() {
            gate.leave();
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

    #[test]
    fn a_free_slot_goes_to_each_waiting_client_in_turn_and_a_full_queue_is_over_its_limit() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let gate = Gate::new(1);
            let running = gate.enter(at(1)).await.unwrap();
            let (order, mut waiting) = (Arc::new(Mutex::new(Vec::new())), Vec::new());
            let flood: Vec<_> = std::iter::repeat_n(1, QUEUE).chain([2, 3]).collect();
            for client in flood {
                let (gate, order) = (gate.clone(), order.clone());
                waiting.push(tokio::spawn(async move {
                    let _permit = gate.enter(at(client)).await.unwrap();
                    order.lock().unwrap().push(client);
                }));
            }
            tokio::task::yield_now().await;
            assert!(gate.enter(at(1)).await.is_none(), "client 1 has a full queue");
            let given_up = tokio::spawn({
                let gate = gate.clone();
                async move { gate.enter(at(4)).await }
            });
            tokio::task::yield_now().await;
            given_up.abort();
            drop(running);
            for task in waiting {
                task.await.unwrap();
            }
            assert_eq!(order.lock().unwrap()[..4], [1, 2, 3, 1], "each client in turn");
            let state = gate.state.lock().unwrap();
            assert_eq!((state.running, state.waiting.len(), state.turn.len()), (0, 0, 0));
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
