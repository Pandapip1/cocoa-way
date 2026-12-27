use std::{io, os::fd::OwnedFd, sync::Arc};

use smithay::backend::allocator::dmabuf::Dmabuf;

/// Gives the pollable fence of a dma-buf's implicit synchronisation: readable once the
/// writers that were queued before the commit have finished.
///
/// Nothing implements this yet. Vulkan has no way to read or set a dma-buf's implicit
/// fence, and the extension that adds it (VK_EXT_external_memory_dma_buf_sync) is not
/// built. Implementing it is what makes commits without an acquire point synchronised.
pub(crate) trait ImplicitSync {
    fn wait_fd(&self, dmabuf: &Dmabuf) -> io::Result<Arc<OwnedFd>>;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Synchronisation {
    Explicit,
    Implicit,
    Unsynchronised,
}

pub(crate) fn synchronisation(has_acquire_point: bool, implicit_available: bool) -> Synchronisation {
    match (has_acquire_point, implicit_available) {
        (true, _) => Synchronisation::Explicit,
        (false, true) => Synchronisation::Implicit,
        (false, false) => Synchronisation::Unsynchronised,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_acquire_point_wins_over_the_implicit_fence() {
        assert_eq!(synchronisation(true, true), Synchronisation::Explicit);
        assert_eq!(synchronisation(true, false), Synchronisation::Explicit);
    }

    #[test]
    fn without_an_acquire_point_the_implicit_fence_is_used_when_the_device_offers_it() {
        assert_eq!(synchronisation(false, true), Synchronisation::Implicit);
    }

    #[test]
    fn without_either_the_commit_is_unsynchronised() {
        assert_eq!(synchronisation(false, false), Synchronisation::Unsynchronised);
    }
}
