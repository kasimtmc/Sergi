//! What is laid over the edited picture: other photos blended in, stickers (our shapes, emoji, cut-outs of photos)
//! and texts; each placed by its centre, width and turn (fractions of the picture, so a crop or a smaller preview
//! keeps them where they were). Only data: the app draws them (with KompozR), the watermark over them.

/// How a photo layer mixes with what is under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    Lighten,
    Darken,
    Difference,
}

impl Blend {
    pub const ALL: [Blend; 8] =
        [Blend::Normal, Blend::Multiply, Blend::Screen, Blend::Overlay, Blend::SoftLight, Blend::Lighten, Blend::Darken, Blend::Difference];
}

/// The letters of a text layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextFace {
    #[default]
    Sans,
    Condensed,
    Serif,
    Mono,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// Another photo, by its file, its edges faded by `feather` (0..=1).
    Photo { path: String, feather: f32 },
    /// One of our drawn shapes, in a colour (ARGB).
    Shape { shape: u16, color: u32 },
    /// An emoji, drawn as text.
    Emoji(String),
    /// A picture with see-through parts (a cut-out of a photo), by its file.
    Cutout { path: String },
    /// A text: its letters (a downloaded Google font by its name, else `face`), colour, and a plate behind it.
    Text { text: String, face: TextFace, font: Option<String>, color: u32, plate: Option<u32>, bold: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub content: Content,
    /// Its centre, fractions of the picture's width and height.
    pub x: f32,
    pub y: f32,
    /// Its width, a fraction of the picture's width (its height follows its own shape).
    pub width: f32,
    /// Degrees, clockwise.
    pub turn: f32,
    /// 0..=1
    pub opacity: f32,
    /// How it mixes with what is under it.
    pub blend: Blend,
    /// A white die-cut edge round it, with a light shadow (a sticker's; shapes and pictures only).
    pub edge: bool,
}

impl Layer {
    /// `content` in the middle, `width` of the picture wide.
    pub fn new(content: Content, width: f32) -> Layer {
        Layer { content, x: 0.5, y: 0.5, width, turn: 0.0, opacity: 1.0, blend: Blend::Normal, edge: false }
    }

    /// The same with a sticker's white edge.
    pub fn edged(self) -> Layer {
        Layer { edge: true, ..self }
    }

    /// Moved by (`dx`, `dy`) (fractions), its centre kept on the picture.
    pub fn moved(&self, dx: f32, dy: f32) -> Layer {
        Layer { x: (self.x + dx).clamp(0.0, 1.0), y: (self.y + dy).clamp(0.0, 1.0), ..self.clone() }
    }

    /// Scaled by `zoom` and turned by `degrees` more (its width kept between 2 % and 4 times the picture's).
    pub fn transformed(&self, zoom: f32, degrees: f32) -> Layer {
        let mut turn = (self.turn + degrees) % 360.0;
        if turn < 0.0 {
            turn += 360.0;
        }
        Layer { width: (self.width * zoom).clamp(0.02, 4.0), turn, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_within_the_picture() {
        let l = Layer::new(Content::Emoji("😀".into()), 0.3);
        let m = l.moved(0.7, -0.6);
        assert_eq!((m.x, m.y), (1.0, 0.0));
    }

    #[test]
    fn scales_and_turns() {
        let l = Layer::new(Content::Shape { shape: 0, color: 0xFFFF0000 }, 0.3).transformed(2.0, -30.0);
        assert!((l.width - 0.6).abs() < 1e-6);
        assert!((l.turn - 330.0).abs() < 1e-4);
        assert_eq!(l.transformed(100.0, 0.0).width, 4.0);
    }
}
