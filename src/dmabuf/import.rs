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
