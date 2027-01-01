//! The texture streaming probe: for each streamed atlas the mip the frame
//! wants, the finest resident mip and the mip the sampled image shows; for
//! each draw on an atlas, the mip that draw alone would want.

use super::Renderer;

/// One streamed atlas, as the last frame left it. Level 0 is full detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamTextureProbe {
    pub texture: usize,
    /// True for a colour chain, false for a normal chain.
    pub color: bool,
    pub width: u32,
    pub height: u32,
    pub original: [u32; 2],
    pub max_image_2d: u32,
    pub levels: u32,
    /// The mip the streamer wants (the finest visible draw's).
    pub wanted: Option<u32>,
    /// The finest mip whose page is resident.
    pub resident: Option<u32>,
    /// The mip last stretched into the sampled image.
    pub shown: Option<u32>,
}

/// One draw on one streamed atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamPartProbe {
    pub texture: usize,
    pub object: usize,
    pub visible: bool,
    /// The mip this draw alone would want. `None` when it is off screen.
    pub wanted: Option<u32>,
}

/// The whole probe.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamProbe {
    pub textures: Vec<StreamTextureProbe>,
    /// Parts examined for demand. Capture with readback for the full list,
    /// including draws skipped once every atlas was known to need mip zero.
    pub parts: Vec<StreamPartProbe>,
}

impl StreamProbe {
    /// One line per atlas, then one per draw.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let level = |value: Option<u32>| value.map_or_else(|| "-".to_owned(), |v| v.to_string());
        let mut out: Vec<String> = self
            .textures
            .iter()
            .map(|t| {
                format!(
                    "texture_stream texture={} kind={} size={}x{} levels={} wanted={} resident={} shown={} source={}x{} max_image_2d={}",
                    t.texture,
                    if t.color { "color" } else { "normal" },
                    t.width,
                    t.height,
                    t.levels,
                    level(t.wanted),
                    level(t.resident),
                    level(t.shown),
                    t.original[0], t.original[1], t.max_image_2d,
                )
            })
            .collect();
        out.extend(self.parts.iter().map(|p| {
            format!(
                "texture_stream_part texture={} object={} visible={} wanted={}",
                p.texture,
                p.object,
                p.visible,
                level(p.wanted),
            )
        }));
        out
    }
}

impl Renderer {
    /// The texture streaming probe for the last drawn frame.
    #[must_use]
    pub fn stream_probe(&self) -> StreamProbe {
        let streamer = &self.gpu.streamer;
        let textures = self
            .gpu
            .stream_sources
            .iter()
            .map(|source| StreamTextureProbe {
                texture: source.index,
                color: source.color,
                width: source.chain.width,
                height: source.chain.height,
                original: source.original,
                max_image_2d: self.gpu.max_image_2d,
                levels: streamer.level_count(source.index),
                wanted: streamer.demand(source.index),
                resident: streamer.finest_resident(source.index),
                shown: source.shown,
            })
            .collect();
        let parts = self
            .stream_parts
            .iter()
            .map(|part| StreamPartProbe {
                texture: part.texture,
                object: part.object,
                visible: part.visible,
                wanted: part
                    .derivatives
                    .and_then(|deriv| streamer.wanted_for(part.texture, deriv)),
            })
            .collect();
        StreamProbe { textures, parts }
    }
}
