use std::{
    io,
    os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
    sync::Arc,
};

use ash::vk;
use smithay::wayland::drm_syncobj::{SyncBackend, SyncTimeline};

use super::vk::{SEMAPHORE_WAIT_FD_EXTENSION, VulkanHost};

const VULKAN_STRUCTURE_TYPE_BASE: i32 = 1_000_000_000;
const VULKAN_STRUCTURE_TYPES_PER_EXTENSION: i32 = 1_000;
const SEMAPHORE_WAIT_FD_EXTENSION_NUMBER: i32 = 9_001;
const SEMAPHORE_WAIT_FD_INFO_OFFSET: i32 = 1;
const SEMAPHORE_WAIT_FD_INFO_STRUCTURE_TYPE: i32 = VULKAN_STRUCTURE_TYPE_BASE
    + (SEMAPHORE_WAIT_FD_EXTENSION_NUMBER - 1) * VULKAN_STRUCTURE_TYPES_PER_EXTENSION
    + SEMAPHORE_WAIT_FD_INFO_OFFSET;
const SIGNAL_VALUE_UNUSED_BY_BINARY: u64 = 0;

#[repr(C)]
struct SemaphoreWaitFdInfo {
    structure_type: vk::StructureType,
    next: *const std::ffi::c_void,
    semaphore: vk::Semaphore,
    value: u64,
}

type GetSemaphoreWaitFd =
    unsafe extern "system" fn(vk::Device, *const SemaphoreWaitFdInfo, *mut i32) -> vk::Result;

/// `vkGetSemaphoreWaitFdMESA`, present when the device has `VK_MESA_semaphore_wait_fd`.
pub(crate) struct SemaphoreWaitFd {
    device: vk::Device,
    get: GetSemaphoreWaitFd,
}

impl SemaphoreWaitFd {
    pub(super) fn load(
        instance: &ash::Instance,
        device: &ash::Device,
        advertised: bool,
    ) -> Option<Self> {
        if !advertised {
            return None;
        }
        let name = c"vkGetSemaphoreWaitFdMESA";
        let address = unsafe { instance.get_device_proc_addr(device.handle(), name.as_ptr()) }?;
        Some(Self {
            device: device.handle(),
            get: unsafe { std::mem::transmute::<unsafe extern "system" fn(), GetSemaphoreWaitFd>(address) },
        })
    }

    fn fd(&self, semaphore: vk::Semaphore, value: u64) -> Result<OwnedFd, vk::Result> {
        let info = SemaphoreWaitFdInfo {
            structure_type: vk::StructureType::from_raw(SEMAPHORE_WAIT_FD_INFO_STRUCTURE_TYPE),
            next: std::ptr::null(),
            semaphore,
            value,
        };
        let mut raw = -1;
        match unsafe { (self.get)(self.device, &info, &mut raw) } {
            vk::Result::SUCCESS => Ok(unsafe { OwnedFd::from_raw_fd(raw) }),
            failure => Err(failure),
        }
    }
}

fn io_error(call: &str, result: vk::Result) -> io::Error {
    io::Error::other(format!("{call} failed: {result}"))
}

/// A client's timeline semaphore, imported into the compositor's Vulkan device.
pub(crate) struct VulkanTimeline {
    host: Arc<VulkanHost>,
    semaphore: vk::Semaphore,
}

impl std::fmt::Debug for VulkanTimeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VulkanTimeline")
            .field("semaphore", &self.semaphore)
            .finish()
    }
}

// SAFETY: A VkSemaphore handle may be used from any thread; the queue is behind a mutex.
unsafe impl Send for VulkanTimeline {}
unsafe impl Sync for VulkanTimeline {}

impl Drop for VulkanTimeline {
    fn drop(&mut self) {
        unsafe { self.host.device().destroy_semaphore(self.semaphore, None) };
    }
}

impl SyncTimeline for VulkanTimeline {
    fn query_signalled_point(&self) -> io::Result<u64> {
        unsafe {
            self.host
                .timeline_semaphore()
                .get_semaphore_counter_value(self.semaphore)
        }
        .map_err(|result| io_error("vkGetSemaphoreCounterValue", result))
    }

    fn signal(&self, point: u64) -> io::Result<()> {
        let info = vk::SemaphoreSignalInfo::default()
            .semaphore(self.semaphore)
            .value(point);
        unsafe { self.host.timeline_semaphore().signal_semaphore(&info) }
            .map_err(|result| io_error("vkSignalSemaphore", result))
    }

    fn wait(&self, point: u64, timeout_nsec: i64) -> io::Result<()> {
        let semaphores = [self.semaphore];
        let values = [point];
        let info = vk::SemaphoreWaitInfo::default()
            .semaphores(&semaphores)
            .values(&values);
        let timeout = u64::try_from(timeout_nsec).unwrap_or(u64::MAX);
        unsafe { self.host.timeline_semaphore().wait_semaphores(&info, timeout) }.map_err(|result| {
            if result == vk::Result::TIMEOUT {
                io::ErrorKind::TimedOut.into()
            } else {
                io_error("vkWaitSemaphores", result)
            }
        })
    }

    fn eventfd(&self, point: u64) -> io::Result<Arc<OwnedFd>> {
        let wait_fd = self.host.semaphore_wait_fd().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                format!("the device lacks {}", SEMAPHORE_WAIT_FD_EXTENSION.to_string_lossy()),
            )
        })?;
        wait_fd
            .fd(self.semaphore, point)
            .map(Arc::new)
            .map_err(|result| io_error("vkGetSemaphoreWaitFdMESA", result))
    }

    fn export_sync_file(&self, point: u64) -> io::Result<OwnedFd> {
        let device = self.host.device();
        let mut export = vk::ExportSemaphoreCreateInfo::default()
            .handle_types(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        let binary = unsafe {
            device.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut export), None)
        }
        .map_err(|result| io_error("vkCreateSemaphore", result))?;
        let result = (|| {
            let waits = [self.semaphore];
            let signals = [binary];
            let stages = [vk::PipelineStageFlags::ALL_COMMANDS];
            let wait_values = [point];
            let signal_values = [SIGNAL_VALUE_UNUSED_BY_BINARY];
            let mut values = vk::TimelineSemaphoreSubmitInfo::default()
                .wait_semaphore_values(&wait_values)
                .signal_semaphore_values(&signal_values);
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&waits)
                .wait_dst_stage_mask(&stages)
                .signal_semaphores(&signals)
                .push_next(&mut values);
            unsafe {
                device.queue_submit(*self.host.queue().lock().unwrap(), &[submit], vk::Fence::null())
            }
            .map_err(|result| io_error("vkQueueSubmit", result))?;
            unsafe {
                self.host.external_semaphore_fd().get_semaphore_fd(
                    &vk::SemaphoreGetFdInfoKHR::default()
                        .semaphore(binary)
                        .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD),
                )
            }
            .map_err(|result| io_error("vkGetSemaphoreFdKHR", result))
        })();
        unsafe { device.destroy_semaphore(binary, None) };
        result.map(|raw| unsafe { OwnedFd::from_raw_fd(raw) })
    }

    fn invalidate(&self) {}
}

/// Imports client timelines into one Vulkan device.
#[derive(Debug)]
pub(crate) struct VulkanBackend {
    host: Arc<VulkanHost>,
}

impl VulkanBackend {
    pub(crate) fn new(host: Arc<VulkanHost>) -> Self {
        Self { host }
    }
}

impl SyncBackend for VulkanBackend {
    type Timeline = VulkanTimeline;

    fn import_timeline(&self, fd: OwnedFd) -> io::Result<Arc<VulkanTimeline>> {
        let device = self.host.device();
        let mut timeline = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        let semaphore = unsafe {
            device.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut timeline), None)
        }
        .map_err(|result| io_error("vkCreateSemaphore", result))?;
        let imported = unsafe {
            self.host.external_semaphore_fd().import_semaphore_fd(
                &vk::ImportSemaphoreFdInfoKHR::default()
                    .semaphore(semaphore)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_FD)
                    .fd(fd.as_raw_fd()),
            )
        };
        match imported {
            Ok(()) => {
                let _ = fd.into_raw_fd();
                Ok(Arc::new(VulkanTimeline {
                    host: self.host.clone(),
                    semaphore,
                }))
            }
            Err(result) => {
                unsafe { device.destroy_semaphore(semaphore, None) };
                Err(io_error("vkImportSemaphoreFdKHR", result))
            }
        }
    }

    fn adopt_timeline(&self, _timeline: &VulkanTimeline) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{os::fd::AsRawFd, sync::Arc};

    use ash::vk;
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
}
