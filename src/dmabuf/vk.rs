use std::{ffi::CStr, fmt};

use ash::{ext, khr, vk};
use smithay::backend::allocator::{Format, Fourcc};

use super::format::{ModifierProps, advertised_formats, vulkan_format};

const ADVERTISED_FOURCCS: [Fourcc; 3] = [Fourcc::Argb8888, Fourcc::Xrgb8888, Fourcc::Abgr8888];

const REQUIRED_DEVICE_EXTENSIONS: [&CStr; 8] = [
    khr::timeline_semaphore::NAME,
    ext::physical_device_drm::NAME,
    ext::image_drm_format_modifier::NAME,
    ext::external_memory_dma_buf::NAME,
    khr::external_memory_fd::NAME,
    khr::external_semaphore_fd::NAME,
    ext::metal_objects::NAME,
    khr::image_format_list::NAME,
];

pub(crate) const SEMAPHORE_WAIT_FD_EXTENSION: &CStr = c"VK_MESA_semaphore_wait_fd";

const QUEUE_FAMILY: u32 = 0;
const QUEUE_PRIORITIES: [f32; 1] = [1.0];

#[derive(Debug)]
pub(crate) enum VulkanError {
    Load(ash::LoadingError),
    Call(&'static str, vk::Result),
    NoDevice,
    NoRenderDevice,
    Feedback(std::io::Error),
    MissingExtension(String),
}

impl fmt::Display for VulkanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(error) => write!(f, "Vulkan loader not found: {error}"),
            Self::Call(call, result) => write!(f, "{call} failed: {result}"),
            Self::NoDevice => write!(f, "no Vulkan physical device"),
            Self::Feedback(error) => write!(f, "dmabuf feedback table failed: {error}"),
            Self::NoRenderDevice => write!(f, "VK_EXT_physical_device_drm reports no render device"),
            Self::MissingExtension(name) => write!(f, "device lacks {name}"),
        }
    }
}

pub(crate) struct VulkanHost {
    _entry: ash::Entry,
    instance: ash::Instance,
    physical: vk::PhysicalDevice,
    device: ash::Device,
    external_memory_fd: khr::external_memory_fd::Device,
    metal_objects: ext::metal_objects::Device,
    external_semaphore_fd: khr::external_semaphore_fd::Device,
    timeline_semaphore: khr::timeline_semaphore::Device,
    semaphore_wait_fd: Option<super::syncobj::SemaphoreWaitFd>,
    queue: std::sync::Mutex<vk::Queue>,
}

impl VulkanHost {
    pub(crate) fn open() -> Result<Self, VulkanError> {
        let entry = unsafe { ash::Entry::load() }.map_err(VulkanError::Load)?;
        let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&application),
                None,
            )
        }
        .map_err(|result| VulkanError::Call("vkCreateInstance", result))?;
        match Self::open_device(&instance) {
            Ok((physical, device, wait_fd)) => Ok(Self {
                external_memory_fd: khr::external_memory_fd::Device::new(&instance, &device),
                external_semaphore_fd: khr::external_semaphore_fd::Device::new(&instance, &device),
                timeline_semaphore: khr::timeline_semaphore::Device::new(&instance, &device),
                semaphore_wait_fd: super::syncobj::SemaphoreWaitFd::load(&instance, &device, wait_fd),
                queue: std::sync::Mutex::new(unsafe { device.get_device_queue(QUEUE_FAMILY, 0) }),
                metal_objects: ext::metal_objects::Device::new(&instance, &device),
                _entry: entry,
                instance,
                physical,
                device,
            }),
            Err(error) => {
                unsafe { instance.destroy_instance(None) };
                Err(error)
            }
        }
    }

    fn open_device(
        instance: &ash::Instance,
    ) -> Result<(vk::PhysicalDevice, ash::Device, bool), VulkanError> {
        let physical = unsafe { instance.enumerate_physical_devices() }
            .map_err(|result| VulkanError::Call("vkEnumeratePhysicalDevices", result))?
            .into_iter()
            .next()
            .ok_or(VulkanError::NoDevice)?;
        let available = unsafe { instance.enumerate_device_extension_properties(physical) }
            .map_err(|result| VulkanError::Call("vkEnumerateDeviceExtensionProperties", result))?;
        for required in REQUIRED_DEVICE_EXTENSIONS {
            let present = available
                .iter()
                .any(|property| property.extension_name_as_c_str() == Ok(required));
            if !present {
                return Err(VulkanError::MissingExtension(
                    required.to_string_lossy().into_owned(),
                ));
            }
        }
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(QUEUE_FAMILY)
            .queue_priorities(&QUEUE_PRIORITIES)];
        let wait_fd = available
            .iter()
            .any(|property| property.extension_name_as_c_str() == Ok(SEMAPHORE_WAIT_FD_EXTENSION));
        let extensions: Vec<_> = REQUIRED_DEVICE_EXTENSIONS
            .iter()
            .copied()
            .chain(wait_fd.then_some(SEMAPHORE_WAIT_FD_EXTENSION))
            .map(|name| name.as_ptr())
            .collect();
        let mut timeline = vk::PhysicalDeviceTimelineSemaphoreFeatures::default().timeline_semaphore(true);
        let device = unsafe {
            instance.create_device(
                physical,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&extensions)
                    .push_next(&mut timeline),
                None,
            )
        }
        .map_err(|result| VulkanError::Call("vkCreateDevice", result))?;
        Ok((physical, device, wait_fd))
    }

    pub(crate) fn device(&self) -> &ash::Device {
        &self.device
    }

    pub(crate) fn external_memory_fd(&self) -> &khr::external_memory_fd::Device {
        &self.external_memory_fd
    }

    pub(crate) fn metal_objects(&self) -> &ext::metal_objects::Device {
        &self.metal_objects
    }

    pub(crate) fn external_semaphore_fd(&self) -> &khr::external_semaphore_fd::Device {
        &self.external_semaphore_fd
    }

    pub(crate) fn timeline_semaphore(&self) -> &khr::timeline_semaphore::Device {
        &self.timeline_semaphore
    }

    pub(crate) fn semaphore_wait_fd(&self) -> Option<&super::syncobj::SemaphoreWaitFd> {
        self.semaphore_wait_fd.as_ref()
    }

    pub(crate) fn queue(&self) -> &std::sync::Mutex<vk::Queue> {
        &self.queue
    }

    pub(crate) fn instance(&self) -> &ash::Instance {
        &self.instance
    }

    pub(crate) fn physical(&self) -> vk::PhysicalDevice {
        self.physical
    }

    pub(crate) fn main_device(&self) -> Result<libc::dev_t, VulkanError> {
        let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
        let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut drm);
        unsafe {
            self.instance
                .get_physical_device_properties2(self.physical, &mut properties)
        };
        if drm.has_render == vk::FALSE {
            return Err(VulkanError::NoRenderDevice);
        }
        Ok(libc::makedev(drm.render_major as _, drm.render_minor as _))
    }

    pub(crate) fn device_name(&self) -> String {
        let properties = unsafe { self.instance.get_physical_device_properties(self.physical) };
        properties
            .device_name_as_c_str()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn modifier_props(&self, format: vk::Format) -> Vec<ModifierProps> {
        let mut count_list = vk::DrmFormatModifierPropertiesListEXT::default();
        let mut properties = vk::FormatProperties2::default().push_next(&mut count_list);
        unsafe {
            self.instance
                .get_physical_device_format_properties2(self.physical, format, &mut properties)
        };
        let count = count_list.drm_format_modifier_count as usize;
        let mut modifiers = vec![vk::DrmFormatModifierPropertiesEXT::default(); count];
        let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
            .drm_format_modifier_properties(&mut modifiers);
        let mut properties = vk::FormatProperties2::default().push_next(&mut list);
        unsafe {
            self.instance
                .get_physical_device_format_properties2(self.physical, format, &mut properties)
        };
        modifiers
            .iter()
            .map(|modifier| ModifierProps {
                modifier: modifier.drm_format_modifier,
                plane_count: modifier.drm_format_modifier_plane_count,
                features: modifier.drm_format_modifier_tiling_features,
            })
            .collect()
    }

    pub(crate) fn formats(&self) -> Vec<Format> {
        let per_fourcc: Vec<_> = ADVERTISED_FOURCCS
            .iter()
            .filter_map(|fourcc| {
                vulkan_format(*fourcc).map(|format| (*fourcc, self.modifier_props(format)))
            })
            .collect();
        advertised_formats(&per_fourcc)
    }
}

impl std::fmt::Debug for VulkanHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VulkanHost").finish_non_exhaustive()
    }
}

impl Drop for VulkanHost {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::backend::allocator::{Fourcc, Modifier};

    const ADVERTISED_FOURCCS: [Fourcc; 3] = [Fourcc::Argb8888, Fourcc::Xrgb8888, Fourcc::Abgr8888];

    #[test]
    fn kosmickrisp_opens_with_the_extensions_the_import_needs() {
        let host = VulkanHost::open().expect("a Vulkan device with the dma-buf extensions");
        assert!(!host.device_name().is_empty());
    }

    #[test]
    fn kosmickrisp_reports_a_render_device_for_the_feedback() {
        let host = VulkanHost::open().expect("a Vulkan device with the dma-buf extensions");
        let device = host.main_device().expect("VK_EXT_physical_device_drm render device");
        assert_ne!(device, 0);
    }

    #[test]
    fn kosmickrisp_advertises_linear_for_every_fourcc() {
        let host = VulkanHost::open().expect("a Vulkan device with the dma-buf extensions");
        let formats = host.formats();
        for fourcc in ADVERTISED_FOURCCS {
            assert!(
                formats
                    .iter()
                    .any(|format| format.code == fourcc && format.modifier == Modifier::Linear),
                "{fourcc:?} has no LINEAR modifier in {formats:?}"
            );
        }
    }
}
