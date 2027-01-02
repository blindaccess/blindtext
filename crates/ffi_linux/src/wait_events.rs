//! `eventfd` to wake another thread and `epoll` to wait on several descriptors.
//!
//! No operation allocates memory after the objects are created: the `epoll` event list is a fixed
//! array.

use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::time::Duration;

use rustix::event::epoll::{self, CreateFlags, Event, EventData, EventFlags};
use rustix::event::{EventfdFlags, Timespec, eventfd};
use rustix::io::Errno;

use crate::counter_descriptor::take_counter;

/// How many events a wait returns at most.
pub const MAX_EVENTS: usize = 16;

/// Non-blocking `eventfd` counter: any thread wakes it, the owning thread consumes it.
#[derive(Debug)]
pub struct Alarm {
    descriptor: OwnedFd,
}

impl Alarm {
    /// Creates the waker, with no pending notice.
    ///
    /// # Errors
    /// System errors when creating the `eventfd`.
    pub fn new() -> rustix::io::Result<Self> {
        let descriptor = eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?;
        Ok(Self { descriptor })
    }

    /// Leaves a pending notice. Several consecutive notices merge into one.
    ///
    /// # Errors
    /// System errors. A full counter already implies a pending notice and is not an error.
    pub fn wake(&self) -> rustix::io::Result<()> {
        loop {
            match rustix::io::write(&self.descriptor, &1_u64.to_ne_bytes()) {
                Ok(_) | Err(Errno::AGAIN) => return Ok(()),
                Err(Errno::INTR) => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// Consumes the pending notice. Returns `false` if there was none.
    ///
    /// # Errors
    /// system errors other than `EAGAIN` and `EINTR`.
    pub fn consume(&self) -> rustix::io::Result<bool> {
        take_counter(&self.descriptor)
    }
}

impl AsFd for Alarm {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}

/// A ready descriptor, with the token it was registered with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventReady {
    pub token: u64,
    /// There is data to read.
    pub reading: bool,
    /// There is room to write.
    pub write_operation: bool,
    /// The other end closed or the descriptor has an error: reading is needed to know which.
    pub shutdown_or_error: bool,
}

/// `epoll` instance with level-triggered notification and its fixed event list.
///
/// Not `Send`: the raw event list carries a pointer due to the kernel format. It is created in the
/// thread that uses it, so the crate needs no `unsafe` to move it.
pub struct WaitEpoll {
    epoll: OwnedFd,
    raw_values: [MaybeUninit<Event>; MAX_EVENTS],
    ready_items: [EventReady; MAX_EVENTS],
}

impl WaitEpoll {
    /// Creates the instance.
    ///
    /// # Errors
    /// System errors when creating the `epoll`.
    pub fn new() -> rustix::io::Result<Self> {
        Ok(Self {
            epoll: epoll::create(CreateFlags::CLOEXEC)?,
            raw_values: [MaybeUninit::uninit(); MAX_EVENTS],
            ready_items: [EventReady::default(); MAX_EVENTS],
        })
    }

    /// Registers a descriptor for reading and, if `write_operation`, also for writing. Closing and errors
    /// are always reported.
    ///
    /// # Errors
    /// System errors, for example if it was already registered.
    pub fn add_to_end<Fd: AsFd>(
        &self,
        descriptor: Fd,
        token: u64,
        write_operation: bool,
    ) -> rustix::io::Result<()> {
        epoll::add(
            &self.epoll,
            descriptor,
            EventData::new_u64(token),
            option_flags(write_operation),
        )
    }

    /// Watches an attribute of the kernel, which tells each change until it is read again.
    ///
    /// # Errors
    /// The kernel does not tell the changes of this file.
    pub fn add_attribute<Fd: AsFd>(&self, descriptor: Fd, token: u64) -> rustix::io::Result<()> {
        let data = EventData::new_u64(token);
        epoll::add(&self.epoll, descriptor, data, EventFlags::PRI)
    }

    /// Changes the interest of an already registered descriptor.
    ///
    /// # Errors
    /// system errors.
    pub fn change<Fd: AsFd>(
        &self,
        descriptor: Fd,
        token: u64,
        write_operation: bool,
    ) -> rustix::io::Result<()> {
        epoll::modify(
            &self.epoll,
            descriptor,
            EventData::new_u64(token),
            option_flags(write_operation),
        )
    }

    /// Waits until `deadline` (no limit with `None`) and returns the ready descriptors, which may be
    /// none if the deadline expired or a signal arrived.
    ///
    /// # Errors
    /// System errors other than `EINTR`.
    pub fn wait_until_ready(
        &mut self,
        deadline: Option<Duration>,
    ) -> rustix::io::Result<&[EventReady]> {
        self.wait_through(deadline, system_wait)
    }

    // The wait with the call to the system given, so that the tests see the time it is asked for.
    fn wait_through(
        &mut self,
        deadline: Option<Duration>,
        call: impl for<'a> FnOnce(
            &OwnedFd,
            &'a mut [MaybeUninit<Event>],
            Option<&Timespec>,
        ) -> rustix::io::Result<&'a [Event]>,
    ) -> rustix::io::Result<&[EventReady]> {
        let upper_bound = deadline.map(|deadline| Timespec {
            tv_sec: i64::try_from(deadline.as_secs()).unwrap_or(i64::MAX),
            tv_nsec: i64::from(deadline.subsec_nanos()),
        });
        let quantity = match call(&self.epoll, &mut self.raw_values, upper_bound.as_ref()) {
            Ok(initialized_items) => {
                for (destination, event) in
                    self.ready_items.iter_mut().zip(initialized_items.iter())
                {
                    let option_flags = event.flags;
                    *destination = EventReady {
                        token: event.data.u64(),
                        reading: option_flags.contains(EventFlags::IN),
                        write_operation: option_flags.contains(EventFlags::OUT),
                        shutdown_or_error: option_flags
                            .intersects(EventFlags::ERR | EventFlags::HUP | EventFlags::RDHUP),
                    };
                }
                initialized_items.len()
            }
            Err(Errno::INTR) => 0,
            Err(error) => return Err(error),
        };
        Ok(self.ready_items.get(..quantity).unwrap_or(&[]))
    }
}

// The call to `epoll_wait`: the events it wrote.
fn system_wait<'a>(
    epoll: &OwnedFd,
    raw_values: &'a mut [MaybeUninit<Event>],
    upper_bound: Option<&Timespec>,
) -> rustix::io::Result<&'a [Event]> {
    let (initialized_items, _) = epoll::wait(epoll, raw_values, upper_bound)?;
    Ok(initialized_items)
}

fn option_flags(write_operation: bool) -> EventFlags {
    let base = EventFlags::IN | EventFlags::RDHUP;
    if write_operation {
        base | EventFlags::OUT
    } else {
        base
    }
}

#[cfg(test)]
mod test_suite {
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use rustix::io::Errno;
    use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};

    use super::{Alarm, Timespec, WaitEpoll, system_wait};
    use crate::send_bytes;

    fn couple() -> rustix::io::Result<(rustix::fd::OwnedFd, rustix::fd::OwnedFd)> {
        socketpair(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::NONBLOCK,
            None,
        )
    }

    #[test]
    fn notices_coalesce_and_are_consumed_once() -> rustix::io::Result<()> {
        let alarm = Alarm::new()?;
        assert!(!alarm.consume()?);
        alarm.wake()?;
        alarm.wake()?;
        assert!(alarm.consume()?);
        assert!(!alarm.consume()?);
        Ok(())
    }

    #[test]
    fn deadline_expires_with_empty_list_when_no_events_arrive() -> rustix::io::Result<()> {
        let (reader, _writer) = couple()?;
        let mut wait_period = WaitEpoll::new()?;
        wait_period.add_to_end(&reader, 7, false)?;
        let deadline = Duration::from_millis(10);
        let start = Instant::now();
        // a signal also ends a wait, so what is left of the time is waited again
        let mut remaining = deadline;
        while !remaining.is_zero() {
            assert_eq!(wait_period.wait_until_ready(Some(remaining))?, []);
            remaining = deadline.saturating_sub(start.elapsed());
        }
        Ok(())
    }

    // The call itself waits all the time, unless a signal ends it. The one that asks again would hide it.
    #[test]
    fn the_system_sleeps_for_the_given_time() {
        let mut wait_period = WaitEpoll::new().unwrap();
        let limit = Timespec {
            tv_sec: 0,
            tv_nsec: 10_000_000,
        };
        loop {
            let start = Instant::now();
            match system_wait(
                &wait_period.epoll,
                &mut wait_period.raw_values,
                Some(&limit),
            ) {
                Ok(events) => {
                    assert!(events.is_empty());
                    assert!(start.elapsed() >= Duration::from_millis(10));
                    break;
                }
                Err(error) => assert_eq!(error, Errno::INTR),
            }
        }
    }

    // The system is asked for exactly the time given, also when a signal ends the wait.
    #[test]
    fn the_system_is_asked_for_the_given_time() -> rustix::io::Result<()> {
        let mut wait_period = WaitEpoll::new()?;
        for (deadline, expected) in [
            (Some(Duration::from_millis(10)), Some((0, 10_000_000))),
            (Some(Duration::from_millis(2500)), Some((2, 500_000_000))),
            (Some(Duration::ZERO), Some((0, 0))),
            (None, None),
        ] {
            let mut asked = None;
            let ready_items = wait_period.wait_through(deadline, |_, _, upper_bound| {
                asked = Some(upper_bound.map(|time| (time.tv_sec, time.tv_nsec)));
                Err(Errno::INTR)
            })?;
            assert_eq!(ready_items, []);
            assert_eq!(asked, Some(expected));
        }
        Ok(())
    }

    #[test]
    fn notifies_read_write_and_close_with_matching_token() -> rustix::io::Result<()> {
        let (reader, output_writer) = couple()?;
        let mut wait_period = WaitEpoll::new()?;
        wait_period.add_to_end(&reader, 7, false)?;
        send_bytes(&output_writer, b"x")?;
        let ready_items = wait_period.wait_until_ready(Some(Duration::from_secs(1)))?;
        assert_eq!(ready_items.len(), 1);
        assert_eq!(ready_items[0].token, 7);
        assert!(ready_items[0].reading && !ready_items[0].write_operation);

        // With write interest, the output socket being empty reports that there is room.
        wait_period.change(&reader, 7, true)?;
        let ready_items = wait_period.wait_until_ready(Some(Duration::from_secs(1)))?;
        assert!(ready_items[0].write_operation);

        drop(output_writer);
        let ready_items = wait_period.wait_until_ready(Some(Duration::from_secs(1)))?;
        assert!(ready_items[0].shutdown_or_error);
        Ok(())
    }

    #[test]
    fn another_thread_wakes_eventfd_waiter() -> rustix::io::Result<()> {
        let alarm = Arc::new(Alarm::new()?);
        let mut wait_period = WaitEpoll::new()?;
        wait_period.add_to_end(&*alarm, 1, false)?;
        let other_item = Arc::clone(&alarm);
        let threadlet = thread::spawn(move || other_item.wake());
        let limit = Instant::now() + Duration::from_secs(5);
        // an interruption gives nothing, and the rest of the time is still waited for
        let tokens = loop {
            let left = limit.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "nobody woke the waiter");
            let ready_items = wait_period.wait_until_ready(Some(left))?;
            if !ready_items.is_empty() {
                break ready_items
                    .iter()
                    .map(|item| item.token)
                    .collect::<Vec<_>>();
            }
        };
        assert_eq!(tokens, [1]);
        assert!(alarm.consume()?);
        assert!(matches!(threadlet.join(), Ok(Ok(()))));
        Ok(())
    }
}
