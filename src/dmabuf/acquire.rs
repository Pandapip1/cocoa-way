use std::{os::fd::OwnedFd, sync::Arc};

use smithay::{
    reexports::rustix::{
        event::{PollFd, PollFlags, poll},
        io::Errno,
        time::Timespec,
    },
    wayland::compositor::{Blocker, BlockerState},
};

const NO_WAIT: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 0,
};

/// Holds a commit back until its acquire point has signalled the wait fd.
#[derive(Debug)]
pub(crate) struct AcquireBlocker {
    fd: Arc<OwnedFd>,
}

impl AcquireBlocker {
    pub(crate) fn new(fd: Arc<OwnedFd>) -> Self {
        Self { fd }
    }
}

impl Blocker for AcquireBlocker {
    fn state(&self) -> BlockerState {
        let mut fds = [PollFd::new(&*self.fd, PollFlags::IN)];
        match poll(&mut fds, Some(&NO_WAIT)) {
            Ok(0) => BlockerState::Pending,
            Ok(_) => BlockerState::Released,
            Err(error) => {
                log::warn!("DMABUF: acquire wait fd cannot be polled: {error}");
                BlockerState::Cancelled
            }
        }
    }
}

/// Runs `wake` on a helper thread once `fd` becomes readable.
pub(crate) fn watch(fd: Arc<OwnedFd>, wake: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let mut fds = [PollFd::new(&*fd, PollFlags::IN)];
        loop {
            match poll(&mut fds, None) {
                Err(Errno::INTR) => continue,
                Ok(_) => break,
                Err(error) => {
                    log::warn!("DMABUF: acquire wait fd cannot be polled: {error}");
                    break;
                }
            }
        }
        wake();
    });
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};

    use smithay::{
        reexports::rustix::io::write,
        reexports::rustix::pipe::pipe,
        wayland::compositor::{Blocker, BlockerState},
    };

    use super::*;

    const SIGNAL_BYTE: [u8; 1] = [1];

    #[test]
    fn the_blocker_stays_pending_until_the_wait_fd_is_readable() {
        let (read, write_end) = pipe().expect("pipe");
        let blocker = AcquireBlocker::new(Arc::new(read));
        assert_eq!(blocker.state(), BlockerState::Pending);
        write(&write_end, &SIGNAL_BYTE).expect("signal");
        assert_eq!(blocker.state(), BlockerState::Released);
    }

    #[test]
    fn the_watcher_wakes_once_the_wait_fd_is_readable() {
        let (read, write_end) = pipe().expect("pipe");
        let (woken, wake_signal) = mpsc::channel();
        watch(Arc::new(read), move || {
            woken.send(()).expect("receiver alive");
        });
        write(&write_end, &SIGNAL_BYTE).expect("signal");
        wake_signal.recv().expect("the watcher wakes");
    }
}
