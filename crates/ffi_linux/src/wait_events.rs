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
    pub fn new_item() -> rustix::io::Result<Self> {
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
        let mut counter = [0_u8; 8];
        loop {
            match rustix::io::read(&self.descriptor, &mut counter) {
                Ok(_) => return Ok(true),
                Err(Errno::AGAIN) => return Ok(false),
                Err(Errno::INTR) => {}
                Err(error) => return Err(error),
            }
        }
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
    pub fn new_item() -> rustix::io::Result<Self> {
        Ok(Self {
            epoll: epoll::create(CreateFlags::CLOEXEC)?,
            raw_values: [MaybeUninit::uninit(); MAX_EVENTS],
            ready_items: [EventReady::default(); MAX_EVENTS],
        })
    }

    /// Registers a descriptor for reading and, if `escritura`, also for writing. Closing and errors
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

    /// Waits until `plazo` (no limit with `None`) and returns the ready descriptors, which may be
    /// none if the deadline expired or a signal arrived.
    ///
    /// # Errors
    /// System errors other than `EINTR`.
    pub fn wait_until_ready(
        &mut self,
        deadline: Option<Duration>,
    ) -> rustix::io::Result<&[EventReady]> {
        let upper_bound = deadline.map(|deadline| Timespec {
            tv_sec: i64::try_from(deadline.as_secs()).unwrap_or(i64::MAX),
            tv_nsec: i64::from(deadline.subsec_nanos()),
        });
        let quantity =
            match epoll::wait(&self.epoll, &mut self.raw_values[..], upper_bound.as_ref()) {
                Ok((initialized_items, _)) => {
                    for (destination, input_event) in
                        self.ready_items.iter_mut().zip(initialized_items.iter())
                    {
                        let option_flags = input_event.flags;
                        *destination = EventReady {
                            token: input_event.data.u64(),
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

    use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};

    use super::{Alarm, WaitEpoll};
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
        let alarm = Alarm::new_item()?;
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
        let mut wait_period = WaitEpoll::new_item()?;
        wait_period.add_to_end(&reader, 7, false)?;
        let deadline = Duration::from_millis(10);
        let start = Instant::now();
        let mut waits = 0;
        wait_out(
            deadline,
            || start.elapsed(),
            |remaining| {
                waits += 1;
                assert_eq!(wait_period.wait_until_ready(Some(remaining))?, []);
                Ok(())
            },
        )?;
        // signals may wake it a few times; a wait that does not sleep turns thousands of times
        assert!(waits < 100, "the wait does not sleep: {waits}");
        Ok(())
    }

    // A signal also ends a wait, so what is left of the time is waited again, at least once.
    fn wait_out(
        deadline: Duration,
        mut elapsed: impl FnMut() -> Duration,
        mut wait: impl FnMut(Duration) -> rustix::io::Result<()>,
    ) -> rustix::io::Result<()> {
        let mut remaining = deadline;
        loop {
            wait(remaining)?;
            remaining = deadline.saturating_sub(elapsed());
            if remaining.is_zero() {
                return Ok(());
            }
        }
    }

    #[test]
    fn the_whole_deadline_is_asked_first_and_the_rest_after_each_wake() -> rustix::io::Result<()> {
        let millis = Duration::from_millis;
        // five wakes without time passing, as with signals, and then a late end
        for times in [vec![millis(0); 5], vec![millis(4)], Vec::new()] {
            let mut clock = times.clone().into_iter();
            let mut asked = Vec::new();
            wait_out(
                millis(10),
                || clock.next().unwrap_or(millis(11)),
                |time| {
                    asked.push(time);
                    Ok(())
                },
            )?;
            assert_eq!(asked[0], millis(10));
            let left: Vec<_> = times
                .iter()
                .map(|time| millis(10).saturating_sub(*time))
                .collect();
            assert_eq!(asked[1..], left);
        }
        Ok(())
    }

    #[test]
    fn notifies_read_write_and_close_with_matching_token() -> rustix::io::Result<()> {
        let (reader, output_writer) = couple()?;
        let mut wait_period = WaitEpoll::new_item()?;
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
        let alarm = Arc::new(Alarm::new_item()?);
        let mut wait_period = WaitEpoll::new_item()?;
        wait_period.add_to_end(&*alarm, 1, false)?;
        let other_item = Arc::clone(&alarm);
        let threadlet = thread::spawn(move || other_item.wake());
        let startup_state = Instant::now();
        let ready_items = wait_period.wait_until_ready(Some(Duration::from_secs(5)))?;
        assert_eq!(ready_items.len(), 1);
        assert_eq!(ready_items[0].token, 1);
        assert!(startup_state.elapsed() < Duration::from_secs(4));
        assert!(alarm.consume()?);
        assert!(threadlet.join().is_ok());
        Ok(())
    }
}
