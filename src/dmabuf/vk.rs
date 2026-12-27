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
