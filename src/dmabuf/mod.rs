mod acquire;
mod format;
mod global;
mod implicit;
mod import;
mod syncobj;
mod vk;

use std::{collections::HashMap, sync::Arc};

use smithay::{
    backend::allocator::dmabuf::Dmabuf,
    reexports::{
        wayland_protocols::wp::linux_dmabuf::zv1::server::{
            zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        },
        wayland_server::{Dispatch, DisplayHandle, GlobalDispatch, protocol::wl_buffer::WlBuffer},
    },
    wayland::{
        buffer::BufferHandler,
        dmabuf::{
            DmabufFeedbackBuilder, DmabufGlobal, DmabufGlobalData, DmabufHandler, DmabufParamsData,
            DmabufState, ImportNotifier, get_dmabuf,
        },
    },
};

pub(crate) use acquire::{AcquireBlocker, watch};
pub(crate) use implicit::{ImplicitSync, Synchronisation, synchronisation};
pub(crate) use format::texture_alpha;
pub(crate) use import::ImportedImage;
pub(crate) use syncobj::{VulkanBackend, VulkanTimeline};
use vk::{VulkanError, VulkanHost};

pub(crate) struct DmabufHost {
    _global: DmabufGlobal,
    vulkan: Arc<VulkanHost>,
    images: HashMap<Dmabuf, ImportedImage>,
}

impl DmabufHost {
    pub(crate) fn new<D>(
        state: &mut DmabufState,
        display: &DisplayHandle,
    ) -> Result<Self, VulkanError>
    where
        D: GlobalDispatch<ZwpLinuxDmabufV1, DmabufGlobalData>
            + BufferHandler
            + DmabufHandler
            + 'static,
    {
        let vulkan = Arc::new(VulkanHost::open()?);
        let feedback = DmabufFeedbackBuilder::new(vulkan.main_device()?, vulkan.formats())
            .build()
            .map_err(VulkanError::Feedback)?;
        Ok(Self {
            _global: state.create_global_with_default_feedback::<D>(display, &feedback),
            vulkan,
            images: HashMap::new(),
        })
    }

    pub(crate) fn import<D>(&mut self, dmabuf: Dmabuf, notifier: ImportNotifier)
    where
        D: Dispatch<ZwpLinuxBufferParamsV1, DmabufParamsData>
            + Dispatch<WlBuffer, Dmabuf>
            + BufferHandler
            + DmabufHandler
            + 'static,
    {
        match self.vulkan.import(&dmabuf) {
            Ok(image) => {
                self.images.insert(dmabuf.clone(), image);
                if notifier.successful::<D>().is_err() {
                    self.images.remove(&dmabuf);
                }
            }
            Err(error) => {
                log::warn!("DMABUF: import failed: {error}");
                notifier.failed();
            }
        }
    }

    /// The syncobj backend, when the device can hand out pollable wait fds for acquire blockers.
    pub(crate) fn explicit_sync_backend(&self) -> Result<VulkanBackend, vk::VulkanError> {
        match self.vulkan.semaphore_wait_fd() {
            Some(_) => Ok(VulkanBackend::new(self.vulkan.clone())),
            None => Err(vk::VulkanError::MissingExtension(
                vk::SEMAPHORE_WAIT_FD_EXTENSION.to_string_lossy().into_owned(),
            )),
        }
    }

    pub(crate) fn image(&self, dmabuf: &Dmabuf) -> Option<&ImportedImage> {
        self.images.get(dmabuf)
    }

    pub(crate) fn release(&mut self, buffer: &WlBuffer) {
        if let Ok(dmabuf) = get_dmabuf(buffer) {
            self.images.remove(dmabuf);
        }
    }
}
