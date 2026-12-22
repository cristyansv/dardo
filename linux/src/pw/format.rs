//! The formats that are offered to the compositor, and the one it chose.
//!
//! Two, both 32-bit RGB: first the plain one, which compositors answer with
//! shared-memory buffers, then the same with the linear DMA-BUF modifier, for
//! compositors such as niri that only share DMA-BUFs and require a modifier.
//! Tiled layouts are never offered, since the CPU cannot read them as rows of
//! pixels.

use pipewire::spa;
use pipewire::spa::param::video::VideoFormat;

use crate::pixels::PixelFormat;

/// `DRM_FORMAT_MOD_LINEAR`: rows of pixels, the only DMA-BUF layout read here.
const MOD_LINEAR: i64 = 0;

/// `SPA_VIDEO_FLAG_MODIFIER`: the negotiated format carries a modifier.
/// Spelled out: libspa's constant sits behind a version feature.
const VIDEO_FLAG_MODIFIER: u32 = 1 << 2;

pub(super) fn layout(f: VideoFormat) -> Option<PixelFormat> {
    // Little-endian 32-bit words: BGRx bytes are B, G, R, x.
    match f {
        VideoFormat::BGRx | VideoFormat::BGRA => Some(PixelFormat::BGRX),
        VideoFormat::RGBx | VideoFormat::RGBA => Some(PixelFormat::RGBX),
        _ => None,
    }
}

/// One `EnumFormat` pod: 32-bit RGB at any size, and with `linear` the
/// linear DMA-BUF modifier, marked mandatory so only a compositor that
/// shares DMA-BUFs matches it.
fn format_pod(linear: bool) -> Result<Vec<u8>, String> {
    use spa::param::format::{FormatProperties, MediaSubtype, MediaType};
    let mut properties = vec![
        spa::pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
        spa::pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        spa::pod::property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBx,
            VideoFormat::RGBA
        ),
        spa::pod::property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            spa::utils::Rectangle {
                width: 1920,
                height: 1080
            },
            spa::utils::Rectangle { width: 1, height: 1 },
            spa::utils::Rectangle {
                width: 8192,
                height: 8192
            }
        ),
        spa::pod::property!(
            FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            spa::utils::Fraction { num: 5, denom: 1 },
            spa::utils::Fraction { num: 0, denom: 1 },
            spa::utils::Fraction { num: 30, denom: 1 }
        ),
    ];
    if linear {
        properties.push(spa::pod::Property {
            key: FormatProperties::VideoModifier.as_raw(),
            flags: spa::pod::PropertyFlags::MANDATORY,
            value: spa::pod::Value::Long(MOD_LINEAR),
        });
    }
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties,
    };
    spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &spa::pod::Value::Object(obj))
        .map(|v| v.0.into_inner())
        .map_err(|_| "pipewire: format pod".to_string())
}

/// The formats offered, in order of preference: shared memory first, so
/// compositors that offer both give that; then linear DMA-BUF for those that
/// require a modifier.
pub(super) fn format_pods() -> Result<[Vec<u8>; 2], String> {
    Ok([format_pod(false)?, format_pod(true)?])
}

/// Whether a negotiated format names the linear modifier. A format with no
/// modifier reads as modifier 0 too, so the flag is checked first.
pub(super) fn is_linear(info: spa::param::video::VideoInfoRaw) -> bool {
    info.flags().bits() & VIDEO_FLAG_MODIFIER != 0 && info.modifier() == MOD_LINEAR as u64
}

pub(super) struct Negotiated {
    pub(super) format: Option<PixelFormat>,
    pub(super) size: [u32; 2],
    /// The format carries the linear modifier, so a DMA-BUF buffer is rows
    /// of pixels. A DMA-BUF under any other format is not read.
    pub(super) linear: bool,
}

#[cfg(test)]
mod tests {
    use spa::param::format::FormatProperties;
    use spa::pod::deserialize::PodDeserializer;
    use spa::pod::{Pod, Property, PropertyFlags, Value};

    use super::*;

    fn properties(bytes: &[u8]) -> (u32, Vec<Property>) {
        let (_, value) = PodDeserializer::deserialize_from::<Value>(bytes).expect("pod parses");
        let Value::Object(obj) = value else {
            panic!("not an object: {value:?}")
        };
        assert_eq!(obj.type_, spa::utils::SpaTypes::ObjectParamFormat.as_raw());
        (obj.id, obj.properties)
    }

    fn find(props: &[Property], key: FormatProperties) -> Option<&Property> {
        props.iter().find(|p| p.key == key.as_raw())
    }

    #[test]
    fn the_plain_format_is_offered_first_and_linear_dma_buf_second() {
        // niri marks Video:modifier mandatory, so an offer without one never
        // links. Both offers keep the same RGB layouts.
        let [plain, linear] = format_pods().unwrap();
        for bytes in [&plain, &linear] {
            let (id, props) = properties(bytes);
            assert_eq!(id, spa::param::ParamType::EnumFormat.as_raw());
            let Some(Property {
                value: Value::Choice(spa::pod::ChoiceValue::Id(choice)),
                ..
            }) = find(&props, FormatProperties::VideoFormat)
            else {
                panic!("no VideoFormat choice: {props:?}")
            };
            let spa::utils::ChoiceEnum::Enum { alternatives, .. } = &choice.1 else {
                panic!("VideoFormat is not an enum: {choice:?}")
            };
            let formats: Vec<_> = alternatives.iter().map(|id| VideoFormat::from_raw(id.0)).collect();
            assert_eq!(
                formats,
                [
                    VideoFormat::BGRx,
                    VideoFormat::BGRA,
                    VideoFormat::RGBx,
                    VideoFormat::RGBA
                ]
            );
            for f in formats {
                assert!(layout(f).is_some(), "{f:?} offered but not readable");
            }
        }
        let (_, plain) = properties(&plain);
        assert!(find(&plain, FormatProperties::VideoModifier).is_none());

        let (_, linear) = properties(&linear);
        let modifier = find(&linear, FormatProperties::VideoModifier).expect("modifier offered");
        // Linear only: a tiled or implicit layout would be read as garbage.
        assert_eq!(modifier.value, Value::Long(MOD_LINEAR));
        assert!(modifier.flags.contains(PropertyFlags::MANDATORY));
    }

    fn negotiated(modifier: Option<i64>) -> spa::param::video::VideoInfoRaw {
        use spa::param::format::{MediaSubtype, MediaType};
        let mut properties = vec![
            spa::pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
            spa::pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
            spa::pod::property!(FormatProperties::VideoFormat, Id, VideoFormat::BGRx),
            spa::pod::property!(
                FormatProperties::VideoSize,
                Rectangle,
                spa::utils::Rectangle {
                    width: 640,
                    height: 480
                }
            ),
        ];
        if let Some(m) = modifier {
            properties.push(Property::new(FormatProperties::VideoModifier.as_raw(), Value::Long(m)));
        }
        let obj = spa::pod::Object {
            type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
            id: spa::param::ParamType::Format.as_raw(),
            properties,
        };
        let bytes =
            spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &Value::Object(obj))
                .unwrap()
                .0
                .into_inner();
        let mut info = spa::param::video::VideoInfoRaw::default();
        info.parse(Pod::from_bytes(&bytes).unwrap()).unwrap();
        assert_eq!(info.size().width, 640);
        info
    }

    #[test]
    fn only_a_linear_modifier_lets_a_dma_buf_be_read() {
        assert!(is_linear(negotiated(Some(MOD_LINEAR))));
        // No modifier (shared memory, or an implicit DMA-BUF layout).
        assert!(!is_linear(negotiated(None)));
        // DRM_FORMAT_MOD_INVALID and a tiled modifier (I915_FORMAT_MOD_X_TILED).
        assert!(!is_linear(negotiated(Some(0x00ff_ffff_ffff_ffff))));
        assert!(!is_linear(negotiated(Some(0x0100_0000_0000_0001))));
    }
}
