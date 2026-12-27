use std::{
    fmt,
    os::fd::{AsFd, AsRawFd, IntoRawFd},
    sync::Arc,
};

use ash::vk;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{MTLResource, MTLTexture};
use smithay::backend::allocator::{Buffer, Fourcc, dmabuf::Dmabuf};

use super::{
    format::vulkan_format,
    vk::VulkanHost,
};

const SINGLE_PLANE: usize = 1;

#[derive(Debug)]
pub(crate) enum ImportError {
    UnsupportedFormat(Fourcc),
    PlaneCount(usize),
    Vulkan(&'static str, vk::Result),
    NoMemoryType,
    NoMetalTexture,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat(fourcc) => write!(f, "dma-buf format {fourcc:?} is not importable"),
            Self::PlaneCount(count) => write!(f, "dma-buf has {count} planes, expected one"),
            Self::Vulkan(call, result) => write!(f, "{call} failed: {result}"),
            Self::NoMemoryType => write!(f, "no memory type fits both the image and the dma-buf"),
            Self::NoMetalTexture => write!(f, "vkExportMetalObjectsEXT returned no MTLTexture"),
        }
    }
}

pub(crate) struct ImportedImage {
    host: Arc<VulkanHost>,
    image: vk::Image,
    memory: vk::DeviceMemory,
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
}

impl ImportedImage {
    pub(crate) fn allocated_bytes(&self) -> usize {
        self.texture.allocatedSize()
    }

    pub(crate) fn texture(&self) -> &ProtocolObject<dyn MTLTexture> {
        &self.texture
    }

    pub(crate) fn texture_handle(&self) -> Retained<ProtocolObject<dyn MTLTexture>> {
        self.texture.clone()
    }
}

impl Drop for ImportedImage {
    fn drop(&mut self) {
        unsafe {
            self.host.device().destroy_image(self.image, None);
            self.host.device().free_memory(self.memory, None);
        }
    }
}

impl VulkanHost {
    pub(crate) fn import(self: &Arc<Self>, dmabuf: &Dmabuf) -> Result<ImportedImage, ImportError> {
        let fourcc = dmabuf.format().code;
        let format = vulkan_format(fourcc).ok_or(ImportError::UnsupportedFormat(fourcc))?;
        if dmabuf.num_planes() != SINGLE_PLANE {
            return Err(ImportError::PlaneCount(dmabuf.num_planes()));
        }
        let size = dmabuf.size();
        let layouts = [vk::SubresourceLayout::default()
            .offset(u64::from(dmabuf.offsets().next().unwrap_or_default()))
            .row_pitch(u64::from(dmabuf.strides().next().unwrap_or_default()))];
        let mut modifier = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
            .drm_format_modifier(dmabuf.format().modifier.into())
            .plane_layouts(&layouts);
        let mut external = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: size.w as u32,
                height: size.h as u32,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::SAMPLED)
            .push_next(&mut modifier)
            .push_next(&mut external);
        let device = self.device();
        let image = unsafe { device.create_image(&info, None) }
            .map_err(|result| ImportError::Vulkan("vkCreateImage", result))?;
        match self.bind_dmabuf_memory(image, dmabuf).and_then(|memory| {
            self.export_texture(image)
                .map(|texture| (memory, texture))
                .inspect_err(|_| unsafe { device.free_memory(memory, None) })
        }) {
            Ok((memory, texture)) => Ok(ImportedImage {
                host: Arc::clone(self),
                image,
                memory,
                texture,
            }),
            Err(error) => {
                unsafe { device.destroy_image(image, None) };
                Err(error)
            }
        }
    }

    fn bind_dmabuf_memory(
        &self,
        image: vk::Image,
        dmabuf: &Dmabuf,
    ) -> Result<vk::DeviceMemory, ImportError> {
        let device = self.device();
        let fd = dmabuf
            .handles()
            .next()
            .and_then(|handle| handle.as_fd().try_clone_to_owned().ok())
            .ok_or(ImportError::PlaneCount(0))?;
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let mut fd_properties = vk::MemoryFdPropertiesKHR::default();
        unsafe {
            self.external_memory_fd().get_memory_fd_properties(
                vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT,
                fd.as_raw_fd(),
                &mut fd_properties,
            )
        }
        .map_err(|result| ImportError::Vulkan("vkGetMemoryFdPropertiesKHR", result))?;
        let compatible = requirements.memory_type_bits & fd_properties.memory_type_bits;
        if compatible == 0 {
            return Err(ImportError::NoMemoryType);
        }
        let mut import = vk::ImportMemoryFdInfoKHR::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT)
            .fd(fd.as_raw_fd());
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let allocate = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(compatible.trailing_zeros())
            .push_next(&mut import)
            .push_next(&mut dedicated);
        let memory = unsafe { device.allocate_memory(&allocate, None) }
            .map_err(|result| ImportError::Vulkan("vkAllocateMemory", result))?;
        let _ = fd.into_raw_fd();
        unsafe { device.bind_image_memory(image, memory, 0) }.map_err(|result| {
            unsafe { device.free_memory(memory, None) };
            ImportError::Vulkan("vkBindImageMemory", result)
        })?;
        Ok(memory)
    }

    fn export_texture(
        &self,
        image: vk::Image,
    ) -> Result<Retained<ProtocolObject<dyn MTLTexture>>, ImportError> {
        let mut texture = vk::ExportMetalTextureInfoEXT::default()
            .image(image)
            .plane(vk::ImageAspectFlags::PLANE_0);
        let mut info = vk::ExportMetalObjectsInfoEXT::default().push_next(&mut texture);
        unsafe {
            (self.metal_objects().fp().export_metal_objects_ext)(self.device().handle(), &mut info)
        };
        let raw = texture.mtl_texture.cast::<ProtocolObject<dyn MTLTexture>>();
        unsafe { Retained::retain(raw) }.ok_or(ImportError::NoMetalTexture)
    }
}

#[cfg(test)]
mod tests {
    use std::os::fd::{FromRawFd, OwnedFd};

    use ash::vk;
    use objc2_metal::MTLTexture;
    use smithay::backend::allocator::{
        Fourcc, Modifier,
        dmabuf::{Dmabuf, DmabufFlags},
    };

    use super::super::vk::VulkanHost;
    use super::*;

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 32;
    const MEMORY_PLANE: u32 = 0;
    const BYTES_PER_PIXEL: u32 = 4;

    struct Exported {
        dmabuf: Dmabuf,
        image: vk::Image,
        memory: vk::DeviceMemory,
    }

    fn export_linear_image(host: &VulkanHost) -> Exported {
        let modifiers = [0u64];
        let mut modifier_list =
            vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(&modifiers);
        let mut external = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::B8G8R8A8_UNORM)
            .extent(vk::Extent3D {
                width: WIDTH,
                height: HEIGHT,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
            .push_next(&mut modifier_list)
            .push_next(&mut external);
        let device = host.device();
        let image = unsafe { device.create_image(&info, None) }.expect("exporter image");
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let mut export = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let allocate = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(requirements.memory_type_bits.trailing_zeros())
            .push_next(&mut export)
            .push_next(&mut dedicated);
        let memory = unsafe { device.allocate_memory(&allocate, None) }.expect("exporter memory");
        unsafe { device.bind_image_memory(image, memory, 0) }.expect("bind exporter memory");
        let raw = unsafe {
            host.external_memory_fd().get_memory_fd(
                &vk::MemoryGetFdInfoKHR::default()
                    .memory(memory)
                    .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT),
            )
        }
        .expect("dma-buf fd of the exporter memory");
        let layout = unsafe {
            device.get_image_subresource_layout(
                image,
                vk::ImageSubresource::default()
                    .aspect_mask(vk::ImageAspectFlags::MEMORY_PLANE_0_EXT),
            )
        };
        let mut builder = Dmabuf::builder(
            (WIDTH as i32, HEIGHT as i32),
            Fourcc::Argb8888,
            Modifier::Linear,
            DmabufFlags::empty(),
        );
        assert!(builder.add_plane(
            unsafe { OwnedFd::from_raw_fd(raw) },
            MEMORY_PLANE,
            layout.offset as u32,
            layout.row_pitch as u32,
        ));
        Exported {
            dmabuf: builder.build().expect("dmabuf description"),
            image,
            memory,
        }
    }

    #[test]
    fn imported_texture_has_the_dmabuf_dimensions() {
        let host = std::sync::Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let exported = export_linear_image(&host);
        let imported = host.import(&exported.dmabuf).expect("import of the exporter's dma-buf");
        assert_eq!(imported.texture().width(), WIDTH as usize);
        assert_eq!(imported.texture().height(), HEIGHT as usize);
        drop(imported);
        unsafe {
            host.device().destroy_image(exported.image, None);
            host.device().free_memory(exported.memory, None);
        }
    }

    #[test]
    fn the_imported_allocation_covers_every_pixel() {
        let host = std::sync::Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let exported = export_linear_image(&host);
        let imported = host.import(&exported.dmabuf).expect("import of the exporter's dma-buf");
        assert!(imported.allocated_bytes() >= (WIDTH * HEIGHT * BYTES_PER_PIXEL) as usize);
    }

    #[test]
    fn a_dmabuf_with_a_format_outside_the_table_is_refused() {
        let host = std::sync::Arc::new(VulkanHost::open().expect("KosmicKrisp device"));
        let mut builder = Dmabuf::builder(
            (WIDTH as i32, HEIGHT as i32),
            Fourcc::Nv12,
            Modifier::Linear,
            DmabufFlags::empty(),
        );
        let file = std::fs::File::open("/dev/null").unwrap();
        assert!(builder.add_plane(OwnedFd::from(file), MEMORY_PLANE, 0, WIDTH));
        let error = host.import(&builder.build().unwrap()).err().expect("refused");
        assert!(matches!(error, ImportError::UnsupportedFormat(Fourcc::Nv12)));
    }
}
