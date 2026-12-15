use blitz_traits::net::Url;
use objc2::{AllocAnyThread as _, rc::autoreleasepool};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSFontWeightMedium,
    NSGraphicsContext, NSImage, NSImageSymbolConfiguration,
};
use objc2_foundation::{NSArray, NSDictionary, NSPoint, NSRect, NSString};

pub(super) struct SymbolImage {
    name: String,
    color: [f64; 4],
}

impl SymbolImage {
    pub(super) const SCHEME: &str = "symbol";
    const POINT_SIZE: f64 = 17.0;
    const SCALE: f64 = 2.0;

    pub(super) fn from_url(url: &Url) -> Option<Self> {
        let color = match url.query_pairs().find(|(key, _)| key == "color") {
            Some((_, value)) => {
                let hex = value.strip_prefix('#')?;
                let bits = u32::from_str_radix(hex, 16).ok()?;
                let rgba = match hex.len() {
                    6 => bits << 8 | 0xff,
                    8 => bits,
                    _ => return None,
                };
                rgba.to_be_bytes().map(|channel| f64::from(channel) / 255.0)
            }
            None => [1.0; 4],
        };
        Some(Self {
            name: url.path().to_owned(),
            color,
        })
    }

    pub(super) fn png(&self) -> Option<Vec<u8>> {
        autoreleasepool(|_| {
            let [r, g, b, a] = self.color;
            let color = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a);
            // SAFETY: NSFontWeightMedium is an immutable AppKit constant.
            let weight = unsafe { NSFontWeightMedium };
            let configuration = NSImageSymbolConfiguration::configurationWithPointSize_weight(
                Self::POINT_SIZE,
                weight,
            )
            .configurationByApplyingConfiguration(
                &NSImageSymbolConfiguration::configurationWithPaletteColors(
                    &NSArray::from_retained_slice(&[color]),
                ),
            );
            let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(&self.name),
                None,
            )?
            .imageWithSymbolConfiguration(&configuration)?;
            let size = image.size();
            // SAFETY: a null plane pointer asks AppKit to allocate the buffer.
            let bitmap = unsafe {
                NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                    NSBitmapImageRep::alloc(),
                    std::ptr::null_mut(),
                    (size.width * Self::SCALE).ceil() as isize,
                    (size.height * Self::SCALE).ceil() as isize,
                    8,
                    4,
                    true,
                    false,
                    NSDeviceRGBColorSpace,
                    0,
                    0,
                )
            }?;
            bitmap.setSize(size);
            let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
            NSGraphicsContext::saveGraphicsState_class();
            NSGraphicsContext::setCurrentContext(Some(&context));
            image.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
            context.flushGraphics();
            NSGraphicsContext::restoreGraphicsState_class();
            // SAFETY: an empty property dictionary is valid for PNG output.
            let data = unsafe {
                bitmap.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
            }?;
            Some(data.to_vec())
        })
    }
}
