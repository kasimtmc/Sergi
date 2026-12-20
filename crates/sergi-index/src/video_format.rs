//! What a video is, for the labels the viewer shows over it ("Dolby Vision", "HDR10", "4K60"): its dynamic range,
//! its size and its frame rate.

/// A video's dynamic range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hdr {
    Sdr,
    Hlg,
    Hdr10,
    Hdr10Plus,
    DolbyVision,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoFormat {
    pub hdr: Hdr,
    pub width: u32,
    pub height: u32,
    /// Frames per second, 0 when unknown.
    pub fps: f32,
}

impl VideoFormat {
    /// Its dynamic range's label, none for SDR.
    pub fn hdr_label(&self) -> Option<&'static str> {
        match self.hdr {
            Hdr::Sdr => None,
            Hdr::Hlg => Some("HLG"),
            Hdr::Hdr10 => Some("HDR10"),
            Hdr::Hdr10Plus => Some("HDR10+"),
            Hdr::DolbyVision => Some("Dolby Vision"),
        }
    }

    /// Its size and rate as cameras write them ("4K60", "1080p30", "8K24"): by the shorter side, the rate rounded;
    /// none under 720 lines.
    pub fn quality_label(&self) -> Option<String> {
        let short = self.width.min(self.height);
        let size = match short {
            s if s >= 4320 => "8K",
            s if s >= 2160 => "4K",
            s if s >= 1440 => "1440p",
            s if s >= 1080 => "1080p",
            s if s >= 720 => "720p",
            _ => return None,
        };
        let fps = self.fps.round() as u32;
        Some(if fps > 0 { format!("{size}{fps}") } else { size.to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_of_a_phone_video() {
        let video = |hdr, width, height, fps| VideoFormat { hdr, width, height, fps };
        let v = video(Hdr::DolbyVision, 3840, 2160, 29.97);
        assert_eq!(v.hdr_label(), Some("Dolby Vision"));
        assert_eq!(v.quality_label().as_deref(), Some("4K30"));
        // a portrait video is measured by its shorter side too
        let p = video(Hdr::Sdr, 1080, 1920, 60.0);
        assert_eq!(p.hdr_label(), None);
        assert_eq!(p.quality_label().as_deref(), Some("1080p60"));
        assert_eq!(video(Hdr::Hlg, 7680, 4320, 0.0).quality_label().as_deref(), Some("8K"));
        assert_eq!(video(Hdr::Sdr, 640, 480, 30.0).quality_label(), None);
    }
}
