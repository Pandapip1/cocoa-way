use ash::vk;
use crate::metal_renderer::TextureAlpha;
use smithay::backend::allocator::{Format, Fourcc, Modifier};

pub(crate) struct ModifierProps {
    pub modifier: u64,
    pub plane_count: u32,
    pub features: vk::FormatFeatureFlags,
}

pub(crate) fn vulkan_format(fourcc: Fourcc) -> Option<vk::Format> {
    match fourcc {
        Fourcc::Argb8888 | Fourcc::Xrgb8888 => Some(vk::Format::B8G8R8A8_UNORM),
        Fourcc::Abgr8888 => Some(vk::Format::R8G8B8A8_UNORM),
        _ => None,
    }
}

pub(crate) fn texture_alpha(fourcc: Fourcc) -> TextureAlpha {
    match fourcc {
        Fourcc::Xrgb8888 => TextureAlpha::Opaque,
        _ => TextureAlpha::Premultiplied,
    }
}

pub(crate) fn advertised_formats(per_fourcc: &[(Fourcc, Vec<ModifierProps>)]) -> Vec<Format> {
    per_fourcc
        .iter()
        .flat_map(|(code, modifiers)| {
            modifiers
                .iter()
                .filter(|props| {
                    props.plane_count == 1
                        && props.features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE)
                })
                .map(|props| Format {
                    code: *code,
                    modifier: Modifier::from(props.modifier),
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ash::vk;
    use smithay::backend::allocator::{Fourcc, Modifier};

    const LINEAR_MODIFIER: u64 = 0;
    const OTHER_MODIFIER: u64 = 0x0c80_0000_0000_0001;
    const SINGLE_PLANE: u32 = 1;
    const TWO_PLANES: u32 = 2;

    fn props(modifier: u64, plane_count: u32, features: vk::FormatFeatureFlags) -> ModifierProps {
        ModifierProps {
            modifier,
            plane_count,
            features,
        }
    }

    #[test]
    fn little_endian_fourccs_map_to_the_vulkan_format_with_the_same_byte_order() {
        assert_eq!(vulkan_format(Fourcc::Argb8888), Some(vk::Format::B8G8R8A8_UNORM));
        assert_eq!(vulkan_format(Fourcc::Xrgb8888), Some(vk::Format::B8G8R8A8_UNORM));
        assert_eq!(vulkan_format(Fourcc::Abgr8888), Some(vk::Format::R8G8B8A8_UNORM));
    }

    #[test]
    fn only_the_fourcc_without_an_alpha_channel_is_opaque() {
        use crate::metal_renderer::TextureAlpha;
        assert_eq!(texture_alpha(Fourcc::Xrgb8888), TextureAlpha::Opaque);
        assert_eq!(texture_alpha(Fourcc::Argb8888), TextureAlpha::Premultiplied);
        assert_eq!(texture_alpha(Fourcc::Abgr8888), TextureAlpha::Premultiplied);
    }

    #[test]
    fn fourccs_outside_the_advertised_set_have_no_vulkan_format() {
        assert_eq!(vulkan_format(Fourcc::Nv12), None);
    }

    #[test]
    fn only_single_plane_sampleable_modifiers_are_advertised() {
        let sampled = vk::FormatFeatureFlags::SAMPLED_IMAGE;
        let table = advertised_formats(&[(
            Fourcc::Argb8888,
            vec![
                props(LINEAR_MODIFIER, SINGLE_PLANE, sampled),
                props(OTHER_MODIFIER, TWO_PLANES, sampled),
                props(OTHER_MODIFIER + 1, SINGLE_PLANE, vk::FormatFeatureFlags::empty()),
            ],
        )]);
        assert_eq!(table.len(), 1);
        assert_eq!(table[0].code, Fourcc::Argb8888);
        assert_eq!(table[0].modifier, Modifier::Linear);
    }

    #[test]
    fn every_fourcc_keeps_its_own_modifiers() {
        let sampled = vk::FormatFeatureFlags::SAMPLED_IMAGE;
        let table = advertised_formats(&[
            (Fourcc::Argb8888, vec![props(OTHER_MODIFIER, SINGLE_PLANE, sampled)]),
            (Fourcc::Abgr8888, vec![props(OTHER_MODIFIER, SINGLE_PLANE, sampled)]),
        ]);
        assert_eq!(table.len(), 2);
        assert_ne!(table[0].code, table[1].code);
    }
}
