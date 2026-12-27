#[cfg(test)]
mod tests {
    use std::{os::fd::AsRawFd, sync::Arc};

    use ash::vk;
    use objc2_metal::MTLSharedEvent;
    use smithay::{
        reexports::rustix::{
            event::{poll, PollFd, PollFlags},
            time::Timespec,
        },
        wayland::drm_syncobj::{SyncBackend, SyncTimeline},
    };

    use super::*;
    use crate::dmabuf::vk::VulkanHost;

    const FIRST_POINT: u64 = 1;
    const LATER_POINT: u64 = 5;
    const NO_TIMEOUT: i64 = 0;
    const GENEROUS_TIMEOUT: i64 = i64::MAX;

    fn client_timeline(host: &VulkanHost) -> (vk::Semaphore, std::os::fd::OwnedFd) {
        let mut export = vk::ExportSemaphoreCreateInfo::default()
            .handle_types(vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_FD);
        let mut timeline = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        let semaphore = unsafe {
            host.device().create_semaphore(
                &vk::SemaphoreCreateInfo::default()
                    .push_next(&mut timeline)
                    .push_next(&mut export),
                None,
            )
        }
        .expect("exportable client timeline");
        let raw = unsafe {
            host.external_semaphore_fd().get_semaphore_fd(
                &vk::SemaphoreGetFdInfoKHR::default()
                    .semaphore(semaphore)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_FD),
            )
        }
        .expect("opaque fd of the client timeline");
        (semaphore, unsafe { std::os::fd::FromRawFd::from_raw_fd(raw) })
    }

    fn imported(host: &Arc<VulkanHost>) -> Arc<VulkanTimeline> {
        let (_client, fd) = client_timeline(host);
        VulkanBackend::new(host.clone())
            .import_timeline(fd)
            .expect("timeline import")
    }

    #[test]
    fn an_imported_timeline_signals_queries_and_waits() {
        let host = Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let timeline = imported(&host);
        assert_eq!(timeline.query_signalled_point().unwrap(), 0);
        assert!(timeline.wait(LATER_POINT, NO_TIMEOUT).is_err());
        timeline.signal(LATER_POINT).unwrap();
        assert_eq!(timeline.query_signalled_point().unwrap(), LATER_POINT);
        timeline.wait(LATER_POINT, GENEROUS_TIMEOUT).unwrap();
    }

    #[test]
    fn a_signal_on_the_importer_side_is_seen_through_the_client_handle() {
        let host = Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let (client, fd) = client_timeline(&host);
        let timeline = VulkanBackend::new(host.clone()).import_timeline(fd).unwrap();
        timeline.signal(FIRST_POINT).unwrap();
        let value = unsafe {
            host.timeline_semaphore()
                .get_semaphore_counter_value(client)
        }
        .unwrap();
        assert_eq!(value, FIRST_POINT);
    }

    #[test]
    fn the_exported_sync_file_is_a_valid_descriptor_once_the_point_is_signalled() {
        let host = Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let timeline = imported(&host);
        timeline.signal(FIRST_POINT).unwrap();
        let file = timeline.export_sync_file(FIRST_POINT).unwrap();
        assert!(file.as_raw_fd() >= 0);
    }

    #[test]
    fn the_wait_fd_becomes_readable_when_the_point_is_signalled() {
        let host = Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let timeline = imported(&host);
        let fd = timeline.eventfd(LATER_POINT).expect("VK_MESA_semaphore_wait_fd");
        let mut fds = [PollFd::new(&*fd, PollFlags::IN)];
        let now = Timespec { tv_sec: 0, tv_nsec: 0 };
        assert_eq!(poll(&mut fds, Some(&now)).unwrap(), 0);
        timeline.signal(LATER_POINT).unwrap();
        assert_eq!(poll(&mut fds, None).unwrap(), 1);
    }

    #[test]
    fn the_timeline_exposes_the_metal_event_that_tracks_its_value() {
        let host = Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let timeline = imported(&host);
        let event = timeline.shared_event().expect("MTLSharedEvent of the timeline");
        timeline.signal(LATER_POINT).unwrap();
        assert_eq!(event.signaledValue(), LATER_POINT);
    }
}
