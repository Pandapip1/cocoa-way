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
