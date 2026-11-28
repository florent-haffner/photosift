//! macOS ImageIO: decodes HEIC (hardware decoder), AVIF and most RAW files straight to a reduced, upright image.

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::data::CFData;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::color_space::CGColorSpace;
use core_graphics::context::CGContext;
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use core_graphics::image::CGImage;
use foreign_types::ForeignType;
use image::RgbImage;
use std::ffi::c_void;

type CGImageSourceRef = *const c_void;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceCreateWithData(data: *const c_void, options: CFDictionaryRef) -> CGImageSourceRef;
    fn CGImageSourceCreateThumbnailAtIndex(src: CGImageSourceRef, i: usize, options: CFDictionaryRef) -> *mut c_void;
    fn CGImageSourceCopyPropertiesAtIndex(src: CGImageSourceRef, i: usize, options: CFDictionaryRef)
    -> CFDictionaryRef;
    static kCGImageSourceCreateThumbnailFromImageAlways: CFStringRef;
    static kCGImageSourceThumbnailMaxPixelSize: CFStringRef;
    static kCGImageSourceCreateThumbnailWithTransform: CFStringRef;
    static kCGImagePropertyPixelWidth: CFStringRef;
    static kCGImagePropertyPixelHeight: CFStringRef;
    static kCGImagePropertyOrientation: CFStringRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

fn key(k: CFStringRef) -> CFString {
    unsafe { CFString::wrap_under_get_rule(k) }
}

fn number(dict: &CFDictionary<CFString, CFType>, k: CFStringRef) -> Option<i64> {
    dict.find(key(k)).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i64())
}

/// (upright image no larger than `max` px, original width, original height as displayed)
pub fn decode(data: &[u8], max: u32) -> Option<(RgbImage, u32, u32)> {
    let cfdata = CFData::from_buffer(data);
    unsafe {
        let src = CGImageSourceCreateWithData(cfdata.as_concrete_TypeRef() as *const c_void, std::ptr::null());
        if src.is_null() {
            return None;
        }
        let result = (|| {
            let props = CGImageSourceCopyPropertiesAtIndex(src, 0, std::ptr::null());
            let (mut w, mut h, orientation) = if props.is_null() {
                (0, 0, 1)
            } else {
                let dict: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_create_rule(props);
                (
                    number(&dict, kCGImagePropertyPixelWidth).unwrap_or(0) as u32,
                    number(&dict, kCGImagePropertyPixelHeight).unwrap_or(0) as u32,
                    number(&dict, kCGImagePropertyOrientation).unwrap_or(1),
                )
            };
            if (5..=8).contains(&orientation) {
                std::mem::swap(&mut w, &mut h);
            }
            let options = CFDictionary::from_CFType_pairs(&[
                (key(kCGImageSourceCreateThumbnailFromImageAlways), CFBoolean::true_value().as_CFType()),
                (key(kCGImageSourceCreateThumbnailWithTransform), CFBoolean::true_value().as_CFType()),
                (key(kCGImageSourceThumbnailMaxPixelSize), CFNumber::from(max as i64).as_CFType()),
            ]);
            let thumb = CGImageSourceCreateThumbnailAtIndex(src, 0, options.as_concrete_TypeRef());
            if thumb.is_null() {
                return None;
            }
            let image = CGImage::from_ptr(thumb as *mut _);
            let (tw, th) = (image.width(), image.height());
            if tw == 0 || th == 0 {
                return None;
            }
            let mut ctx = CGContext::create_bitmap_context(
                None,
                tw,
                th,
                8,
                tw * 4,
                &CGColorSpace::create_device_rgb(),
                core_graphics::base::kCGImageAlphaPremultipliedLast,
            );
            // white under transparent areas, as a viewer shows them
            ctx.set_rgb_fill_color(1.0, 1.0, 1.0, 1.0);
            let rect = CGRect::new(&CGPoint::new(0.0, 0.0), &CGSize::new(tw as f64, th as f64));
            ctx.fill_rect(rect);
            ctx.draw_image(rect, &image);
            let rgba = ctx.data();
            let mut rgb = Vec::with_capacity(tw * th * 3);
            for px in rgba.as_chunks::<4>().0 {
                rgb.extend_from_slice(&px[..3]);
            }
            let img = RgbImage::from_raw(tw as u32, th as u32, rgb)?;
            if w == 0 {
                (w, h) = (img.width(), img.height());
            }
            Some((img, w, h))
        })();
        CFRelease(src);
        result
    }
}
