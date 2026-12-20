//! What an edit is: one value per tool (not a list of steps), so undo is a stack of these.

/// A rectangle in fractions of the picture it crops (0..=1), after turning, flipping and straightening.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect01 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The light and color tools, each −1..=1 (0: no change).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjust {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    /// Warmer (yellow) up, cooler (blue) down.
    pub temperature: f32,
    /// Magenta up, green down.
    pub tint: f32,
    pub saturation: f32,
    pub sharpness: f32,
    /// Darker corners up, lighter down.
    pub vignette: f32,
    /// The middle tones up or down, black and white staying.
    pub brightness: f32,
    /// All of it towards white or black.
    pub lightness: f32,
    /// Where the light end is: whiter up.
    pub whites: f32,
    /// Where the dark end is: lighter up.
    pub blacks: f32,
    /// Saturation, more where there is little of it.
    pub vibrance: f32,
    /// Fewer tones (0..=1).
    pub posterize: f32,
    /// Blacks lifted, colours paler (0..=1).
    pub fade: f32,
    /// The contrast of things with what is round them.
    pub clarity: f32,
    /// A film's grain (0..=1).
    pub grain: f32,
    /// Noise taken away (0..=1).
    pub denoise: f32,
    /// A pencil drawing of it (0..=1).
    pub sketch: f32,
    /// Colour fringes towards the edges (0..=1).
    pub dispersion: f32,
    /// A sensor's coloured noise (0..=1).
    pub noise: f32,
}

/// One of [`Adjust`]'s tools, as the editor lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Temperature,
    Tint,
    Saturation,
    Sharpness,
    Vignette,
    Brightness,
    Lightness,
    Whites,
    Blacks,
    Vibrance,
    Posterize,
    Fade,
    Clarity,
    Grain,
    Denoise,
    Sketch,
    Dispersion,
    Noise,
}

impl Tool {
    /// The light.
    pub const TONE: [Tool; 8] = [
        Tool::Exposure,
        Tool::Brightness,
        Tool::Contrast,
        Tool::Lightness,
        Tool::Highlights,
        Tool::Shadows,
        Tool::Whites,
        Tool::Blacks,
    ];
    /// The colours.
    pub const COLOR: [Tool; 5] = [Tool::Saturation, Tool::Vibrance, Tool::Temperature, Tool::Tint, Tool::Posterize];
    /// The details and effects.
    pub const DETAIL: [Tool; 9] = [
        Tool::Fade,
        Tool::Sharpness,
        Tool::Clarity,
        Tool::Vignette,
        Tool::Grain,
        Tool::Denoise,
        Tool::Sketch,
        Tool::Dispersion,
        Tool::Noise,
    ];

    pub fn all() -> impl Iterator<Item = Tool> {
        Tool::TONE.into_iter().chain(Tool::COLOR).chain(Tool::DETAIL)
    }

    /// Whether it only goes up from 0 (an effect there is more or less of).
    pub fn one_way(self) -> bool {
        matches!(
            self,
            Tool::Posterize | Tool::Fade | Tool::Grain | Tool::Denoise | Tool::Sketch | Tool::Dispersion | Tool::Noise
        )
    }
}

impl Adjust {
    pub fn is_identity(&self) -> bool {
        *self == Adjust::default()
    }

    fn slot(&mut self, t: Tool) -> &mut f32 {
        match t {
            Tool::Exposure => &mut self.exposure,
            Tool::Contrast => &mut self.contrast,
            Tool::Highlights => &mut self.highlights,
            Tool::Shadows => &mut self.shadows,
            Tool::Temperature => &mut self.temperature,
            Tool::Tint => &mut self.tint,
            Tool::Saturation => &mut self.saturation,
            Tool::Sharpness => &mut self.sharpness,
            Tool::Vignette => &mut self.vignette,
            Tool::Brightness => &mut self.brightness,
            Tool::Lightness => &mut self.lightness,
            Tool::Whites => &mut self.whites,
            Tool::Blacks => &mut self.blacks,
            Tool::Vibrance => &mut self.vibrance,
            Tool::Posterize => &mut self.posterize,
            Tool::Fade => &mut self.fade,
            Tool::Clarity => &mut self.clarity,
            Tool::Grain => &mut self.grain,
            Tool::Denoise => &mut self.denoise,
            Tool::Sketch => &mut self.sketch,
            Tool::Dispersion => &mut self.dispersion,
            Tool::Noise => &mut self.noise,
        }
    }

    pub fn get(&self, t: Tool) -> f32 {
        *self.clone().slot(t)
    }

    /// The same with `t` set to `v` (clamped to −1..=1, or 0..=1 for a one-way tool).
    pub fn with(mut self, t: Tool, v: f32) -> Adjust {
        *self.slot(t) = v.clamp(if t.one_way() { 0.0 } else { -1.0 }, 1.0);
        self
    }

    /// Only what changes each pixel by itself (what a colour table can hold).
    pub fn per_pixel(self) -> Adjust {
        Adjust { sharpness: 0.0, vignette: 0.0, clarity: 0.0, grain: 0.0, denoise: 0.0, sketch: 0.0, dispersion: 0.0, noise: 0.0, ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    Vivid,
    Warm,
    Cool,
    Mono,
    Sepia,
    Faded,
    Drama,
    Film,
}

impl Filter {
    pub const ALL: [Filter; 8] =
        [Filter::Vivid, Filter::Warm, Filter::Cool, Filter::Mono, Filter::Sepia, Filter::Faded, Filter::Drama, Filter::Film];
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditStack {
    /// The people in it beautified (before the crop and colour).
    pub beauty: crate::beauty::Beauty,
    /// Which picture the edit starts from: 0 the photo, 1… what AI tools made (the editor keeps them).
    pub base: u32,
    pub crop: Option<Rect01>,
    /// Clockwise quarter turns (0..=3).
    pub quarter_turns: u8,
    pub flip_h: bool,
    /// Degrees, −45..=45 (clockwise up).
    pub straighten: f32,
    /// Tilted in depth, −1..=1 each: the right side away up, the bottom away up.
    pub tilt: (f32, f32),
    /// Bent as a lens does, −1..=1 (swollen down, drawn in up).
    pub bend: f32,
    /// The corners pulled (top left, top right, bottom right, bottom left), fractions of the turned picture.
    pub free: [(f32, f32); 4],
    pub adjust: Adjust,
    pub curves: crate::grade::Curves,
    pub hsl: crate::grade::Hsl,
    pub filter: Option<Filter>,
    /// 0..=1 of the filter.
    pub filter_strength: f32,
    /// Photos, stickers and texts laid over the picture, the first lowest (drawn by the app: `render` leaves
    /// them out).
    pub layers: Vec<crate::layers::Layer>,
    /// What is drawn over the picture and its layers, the first lowest (by the app too).
    pub strokes: Vec<crate::markup::Stroke>,
    /// The frame or caption drawn over the picture and its layers (by the app too).
    pub watermark: Option<crate::Watermark>,
}

impl Default for EditStack {
    fn default() -> EditStack {
        EditStack {
            beauty: crate::beauty::Beauty::default(),
            base: 0,
            crop: None,
            quarter_turns: 0,
            flip_h: false,
            straighten: 0.0,
            tilt: (0.0, 0.0),
            bend: 0.0,
            free: [(0.0, 0.0); 4],
            curves: Default::default(),
            hsl: Default::default(),
            adjust: Adjust::default(),
            filter: None,
            filter_strength: 1.0,
            layers: Vec::new(),
            strokes: Vec::new(),
            watermark: None,
        }
    }
}

impl EditStack {
    pub fn is_identity(&self) -> bool {
        self.base == 0
            && self.beauty.is_identity()
            && self.crop.is_none()
            && self.quarter_turns.is_multiple_of(4)
            && !self.flip_h
            && !self.has_warp()
            && self.adjust.is_identity()
            && self.curves.is_identity()
            && self.hsl.is_identity()
            && (self.filter.is_none() || self.filter_strength == 0.0)
            && self.layers.is_empty()
            && self.strokes.is_empty()
            && self.watermark.is_none()
    }

    pub fn has_geometry(&self) -> bool {
        self.crop.is_some() || !self.quarter_turns.is_multiple_of(4) || self.flip_h || self.has_warp()
    }

    /// Its colours and details alone: the picture not turned, warped or cropped.
    pub fn flat(&self) -> EditStack {
        EditStack {
            crop: None,
            quarter_turns: 0,
            flip_h: false,
            straighten: 0.0,
            tilt: (0.0, 0.0),
            bend: 0.0,
            free: [(0.0, 0.0); 4],
            ..self.clone()
        }
    }

    pub fn has_warp(&self) -> bool {
        self.straighten != 0.0 || self.tilt != (0.0, 0.0) || self.bend != 0.0 || self.free != [(0.0, 0.0); 4]
    }

    /// What is shown turned clockwise, uncropped.
    pub fn turn(&mut self) {
        self.quarter_turns = (self.quarter_turns + if self.flip_h { 3 } else { 1 }) % 4;
        self.tilt = (-self.tilt.1, self.tilt.0);
        let turned = self.free.map(|(x, y)| (-y, x));
        self.free = [turned[3], turned[0], turned[1], turned[2]];
        self.crop = None;
    }

    /// What is shown mirrored.
    pub fn mirror(&mut self) {
        self.flip_h = !self.flip_h;
        self.straighten = -self.straighten;
        self.tilt.0 = -self.tilt.0;
        let f = self.free.map(|(x, y)| (-x, y));
        self.free = [f[1], f[0], f[3], f[2]];
        if let Some(c) = &mut self.crop {
            c.x = 1.0 - c.x - c.w;
        }
    }

    /// What is shown upside down, left staying left (mirrored and turned halfway round).
    pub fn mirror_down(&mut self) {
        self.flip_h = !self.flip_h;
        self.quarter_turns = (self.quarter_turns + 2) % 4;
        self.straighten = -self.straighten;
        self.tilt.1 = -self.tilt.1;
        let f = self.free.map(|(x, y)| (x, -y));
        self.free = [f[3], f[2], f[1], f[0]];
        if let Some(c) = &mut self.crop {
            c.y = 1.0 - c.y - c.h;
        }
    }
}
