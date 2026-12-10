//! Atlas Manager: one packed texture per category with UV lookup, PNG overrides/export and
//! in-place dynamic sprite updates (used for animated water).
//!
//! Categories are kept in separate textures on purpose: the world pass binds only the block
//! atlas, the GUI only the GUI/items atlases, so no single giant texture has to be resident
//! and sampled by every pass.

use crate::image::Image;
use crate::procedural;
use crate::texture_packer::{self, PackedRect};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AtlasKind {
    Blocks,
    Items,
    Entities,
    Gui,
    Particles,
}

impl AtlasKind {
    pub const ALL: [AtlasKind; 5] = [AtlasKind::Blocks, AtlasKind::Items, AtlasKind::Entities, AtlasKind::Gui, AtlasKind::Particles];

    pub fn file_name(self) -> &'static str {
        match self {
            AtlasKind::Blocks => "blocks_atlas.png",
            AtlasKind::Items => "items_atlas.png",
            AtlasKind::Entities => "entities_atlas.png",
            AtlasKind::Gui => "gui_atlas.png",
            AtlasKind::Particles => "particles_atlas.png",
        }
    }
    pub fn folder(self) -> &'static str {
        match self {
            AtlasKind::Blocks => "blocks",
            AtlasKind::Items => "items",
            AtlasKind::Entities => "entities",
            AtlasKind::Gui => "gui",
            AtlasKind::Particles => "particles",
        }
    }
    /// Pixels of extruded padding around each sprite.
    fn padding(self) -> u32 {
        match self {
            // 4: with sprites a multiple of 4 wide, every tile then starts on a multiple of 4,
            // so the GPU's 2× and 4× smaller mip levels never mix neighbouring tiles.
            AtlasKind::Blocks => 4,
            _ => 1,
        }
    }
}

/// Normalized UV rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvRect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

/// Region of the atlas that changed and must be re-uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub struct TextureAtlas {
    kind: AtlasKind,
    sprites: Vec<(String, Image)>,
    names: HashMap<String, usize>,
    image: Image,
    rects: Vec<PackedRect>,
    uvs: Vec<UvRect>,
    /// Bumped whenever the atlas is repacked (size/layout may change → recreate GPU texture).
    generation: u64,
    dirty: Vec<DirtyRect>,
}

impl TextureAtlas {
    pub fn build(kind: AtlasKind, sprites: Vec<(String, Image)>) -> Result<Self, String> {
        let names = sprites.iter().enumerate().map(|(i, (n, _))| (n.clone(), i)).collect();
        let mut atlas = Self {
            kind,
            sprites,
            names,
            image: Image::new(1, 1),
            rects: vec![],
            uvs: vec![],
            generation: 0,
            dirty: vec![],
        };
        atlas.repack()?;
        Ok(atlas)
    }

    fn repack(&mut self) -> Result<(), String> {
        let pad = self.kind.padding();
        let sizes: Vec<(u32, u32)> = self.sprites.iter().map(|(_, i)| (i.width, i.height)).collect();
        let packed = texture_packer::pack(&sizes, pad, 4096).ok_or_else(|| format!("{:?} atlas does not fit 4096x4096", self.kind))?;
        let mut image = Image::new(packed.width, packed.height);
        for ((_, sprite), r) in self.sprites.iter().zip(&packed.rects) {
            image.blit_extruded(sprite, r.x, r.y, pad);
        }
        let (aw, ah) = (packed.width as f32, packed.height as f32);
        self.uvs = packed
            .rects
            .iter()
            .map(|r| UvRect { min: [r.x as f32 / aw, r.y as f32 / ah], max: [(r.x + r.w) as f32 / aw, (r.y + r.h) as f32 / ah] })
            .collect();
        self.rects = packed.rects;
        self.image = image;
        self.generation += 1;
        self.dirty.clear();
        Ok(())
    }

    pub fn kind(&self) -> AtlasKind {
        self.kind
    }
    pub fn image(&self) -> &Image {
        &self.image
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn len(&self) -> usize {
        self.sprites.len()
    }
    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
    }
    pub fn uv(&self, id: usize) -> UvRect {
        self.uvs.get(id).copied().unwrap_or(UvRect { min: [0.0; 2], max: [0.0; 2] })
    }
    /// Index of a sprite by name.
    pub fn names_index(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    pub fn uvs(&self) -> &[UvRect] {
        &self.uvs
    }
    pub fn rect(&self, id: usize) -> PackedRect {
        self.rects[id]
    }
    pub fn id(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }
    pub fn name(&self, id: usize) -> &str {
        &self.sprites[id].0
    }

    /// Replaces a sprite. Same size → in-place write + dirty rect (cheap partial upload);
    /// different size → full repack (generation changes).
    pub fn update_sprite(&mut self, id: usize, img: Image) -> Result<(), String> {
        let Some(slot) = self.sprites.get_mut(id) else { return Err(format!("sprite {id} out of range")) };
        if slot.1.width == img.width && slot.1.height == img.height {
            let r = self.rects[id];
            let pad = self.kind.padding();
            self.image.blit_extruded(&img, r.x, r.y, pad);
            slot.1 = img;
            self.dirty.push(DirtyRect { x: r.x - pad, y: r.y - pad, w: r.w + 2 * pad, h: r.h + 2 * pad });
            Ok(())
        } else {
            slot.1 = img;
            self.repack()
        }
    }

    /// Returns and clears pending partial updates.
    pub fn take_dirty(&mut self) -> Vec<DirtyRect> {
        std::mem::take(&mut self.dirty)
    }

    pub fn export_png(&self, dir: &Path) -> Result<(), String> {
        self.image.save_png(&dir.join(self.kind.file_name()))
    }
}

pub struct AtlasManager {
    atlases: Vec<TextureAtlas>,
    /// Height maps of the block textures (same layout as the blocks atlas) for the relief
    /// shaders. Built on first use: with relief off it is never needed.
    relief: std::sync::OnceLock<TextureAtlas>,
    water_frame: u32,
    /// Finished water animation frames (built once, then only copied in).
    water_frames: Vec<Option<Image>>,
    /// Upscale factor of the built-in base (1 = 16×).
    scale: u32,
    /// Cartoon pack: water frames go through the toon filter too.
    toon: bool,
    animate_water: bool,
}

impl AtlasManager {
    /// Builds all atlases from procedural sprites, applying PNG overrides from
    /// `override_dir/<category>/<sprite>.png` when present.
    pub fn new(override_dir: Option<&Path>) -> Result<Self, String> {
        Self::load(crate::packs::DEFAULT_PACK, None, override_dir)
    }

    /// Builds the atlases for a resource pack: the built-in base of `pack_id` (16× or a smooth
    /// HD upscale), then the user pack at `user_pack` on top, then loose legacy overrides.
    pub fn load(pack_id: &str, user_pack: Option<&Path>, override_dir: Option<&Path>) -> Result<Self, String> {
        let scale = crate::packs::base_scale(pack_id);
        procedural::hd::set_dust(pack_id == crate::packs::DUST_PACK);
        let toon = crate::packs::is_toon(pack_id) || pack_id.starts_with("user:");
        let mut atlases = Vec::new();
        let mut animate_water = true;
        for kind in AtlasKind::ALL {
            let mut sprites = procedural::sprites(kind);
            // Item and particle icons are 16-px pixel art: more than 32 px per sprite only costs
            // memory and load time (the hand model reads them at 16×16 anyway).
            let kscale = if matches!(kind, AtlasKind::Items | AtlasKind::Particles) { scale.min(2) } else { scale };
            // Block, item and particle art gets the HD treatment; GUI icons and skins stay as they are.
            if matches!(kind, AtlasKind::Blocks | AtlasKind::Items | AtlasKind::Particles) {
                // Every sprite on its own core: the filters are the slow part of loading.
                use rayon::prelude::*;
                sprites.par_iter_mut().for_each(|(name, img)| {
                    if toon {
                        if kind == AtlasKind::Blocks {
                            crate::packs::vibrant(img);
                            let seed = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                            *img = crate::packs::toon_seeded(img, 16 * kscale, crate::packs::toon_bevel(name), seed);
                        } else {
                            crate::packs::vibrant(img);
                            crate::packs::vibrant(img);
                            *img = crate::packs::upscale(img, kscale);
                        }
                        return;
                    }
                    // HD packs: blocks with an HD painter are drawn at full resolution
                    // (real detail); the rest is a smooth upscale of the 16× art.
                    let hd = if kscale > 1 && kind == AtlasKind::Blocks { procedural::hd::block(name, 16 * kscale) } else { None };
                    let native = kscale == 1 || hd.is_some();
                    match hd {
                        Some(mut big) => {
                            crate::packs::vibrant(&mut big);
                            *img = big;
                        }
                        None => {
                            crate::packs::vibrant(img);
                            if kscale > 1 {
                                *img = crate::packs::upscale(img, kscale);
                            }
                        }
                    }
                    // A little relief on solid block textures (not on animated water).
                    if native && kind == AtlasKind::Blocks && name != "water" && name != "lava" {
                        crate::packs::emboss(img, if img.width <= 16 { 0.45 } else { 1.6 });
                    }
                });
            }
            if let Some(pack) = user_pack {
                let applied = crate::packs::apply_user_pack(pack, kind, &mut sprites);
                if kind == AtlasKind::Blocks && applied.iter().any(|name| name == "water") {
                    animate_water = false;
                }
            }
            if let Some(dir) = override_dir {
                for (name, img) in sprites.iter_mut() {
                    let p = dir.join(kind.folder()).join(format!("{name}.png"));
                    if p.exists() {
                        match Image::load_png(&p) {
                            Ok(o) => {
                                log::info!("texture override: {}", p.display());
                                if kind == AtlasKind::Blocks && name == "water" { animate_water = false; }
                                *img = o;
                            }
                            Err(e) => log::warn!("override failed: {e}"),
                        }
                    }
                }
            }
            atlases.push(TextureAtlas::build(kind, sprites)?);
        }
        Ok(Self { atlases, relief: std::sync::OnceLock::new(), water_frame: 0, water_frames: vec![None; 16], scale, toon, animate_water })
    }

    /// Height maps of the block textures, packed exactly like the blocks atlas.
    pub fn relief(&self) -> &TextureAtlas {
        self.relief.get_or_init(|| {
            use rayon::prelude::*;
            let blocks = &self.atlases[AtlasKind::Blocks as usize];
            let heights: Vec<(String, Image)> = blocks.sprites.par_iter().map(|(n, img)| (n.clone(), crate::packs::height_map(img))).collect();
            TextureAtlas::build(AtlasKind::Blocks, heights).unwrap_or_else(|_| TextureAtlas::build(AtlasKind::Blocks, Vec::new()).expect("empty atlas"))
        })
    }

    /// True once the relief height maps exist (built by the first `relief()` call).
    pub fn has_relief(&self) -> bool {
        self.relief.get().is_some()
    }

    pub fn get(&self, kind: AtlasKind) -> &TextureAtlas {
        &self.atlases[kind as usize]
    }
    pub fn get_mut(&mut self, kind: AtlasKind) -> &mut TextureAtlas {
        &mut self.atlases[kind as usize]
    }

    pub fn export_all(&self, dir: &Path) -> Result<(), String> {
        for a in &self.atlases {
            a.export_png(dir)?;
        }
        Ok(())
    }

    /// Advances texture animations (water). Returns true if anything changed.
    pub fn animate(&mut self, time_s: f32) -> bool {
        if !self.animate_water { return false; }
        let frame = (time_s * 6.0) as u32 % 16;
        if frame == self.water_frame {
            return false;
        }
        self.water_frame = frame;
        let (scale, toon) = (self.scale, self.toon);
        let id = procedural::tiles::WATER as usize;
        if self.get(AtlasKind::Blocks).sprites[id].1.width != 16 * scale {
            return false; // overridden by a pack with another size: keep it static
        }
        // Each frame is painted and filtered once, then reused.
        let slot = &mut self.water_frames[frame as usize];
        if slot.is_none() {
            let mut img = procedural::water_frame(frame);
            crate::packs::vibrant(&mut img);
            *slot = Some(if toon {
                crate::packs::toon(&img, 16 * scale, 0.0)
            } else if scale > 1 {
                crate::packs::upscale(&img, scale)
            } else {
                img
            });
        }
        let img = self.water_frames[frame as usize].clone().expect("frame just built");
        self.get_mut(AtlasKind::Blocks).update_sprite(id, img).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_water_override_survives_animation() {
        let dir = std::env::temp_dir().join(format!("wolfcraft_water_{}", std::process::id()));
        let mut water = Image::new(16, 16);
        for pixel in water.pixels.chunks_exact_mut(4) { pixel.copy_from_slice(&[30, 80, 120, 184]); }
        water.save_png(&dir.join("blocks/water.png")).unwrap();
        for legacy in [false, true] {
            let mut m = if legacy { AtlasManager::load(crate::packs::DEFAULT_PACK, None, Some(&dir)) }
                else { AtlasManager::load(crate::packs::DEFAULT_PACK, Some(&dir), None) }.unwrap();
            assert!(!m.animate(1.0));
            let atlas = m.get(AtlasKind::Blocks);
            let rect = atlas.rect(procedural::tiles::WATER as usize);
            assert_eq!(atlas.image().crop(rect.x, rect.y, rect.w, rect.h), water);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn relief_atlas_matches_the_blocks_atlas() {
        for pack in ["builtin:16", "builtin:64"] {
            let m = AtlasManager::load(pack, None, None).unwrap();
            let (b, r) = (m.get(AtlasKind::Blocks), m.relief());
            assert_eq!(b.uvs(), r.uvs(), "{pack}: same layout");
            assert_eq!((b.image().width, b.image().height), (r.image().width, r.image().height));
            // Cobblestone has deep mortar and high stones.
            let id = b.names_index("cobblestone").unwrap();
            let rect = &r.rects[id];
            let (mut lo, mut hi) = (255u8, 0u8);
            for y in rect.y..rect.y + rect.h {
                for x in rect.x..rect.x + rect.w {
                    let v = r.image().get(x, y)[0];
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            assert!(lo < 60 && hi > 200, "{pack}: cobblestone relief spans the range ({lo}..{hi})");
        }
    }

    #[test]
    fn all_atlases_build_and_export() {
        let m = AtlasManager::new(None).unwrap();
        for kind in AtlasKind::ALL {
            let a = m.get(kind);
            assert!(!a.is_empty(), "{kind:?} empty");
            for i in 0..a.len() {
                let uv = a.uv(i);
                assert!(uv.min[0] < uv.max[0] && uv.max[0] <= 1.0 && uv.max[1] <= 1.0);
            }
        }
        let dir = std::env::temp_dir().join("wolfcraft_atlas_test");
        m.export_all(&dir).unwrap();
        assert!(dir.join("gui_atlas.png").exists());
        let back = Image::load_png(&dir.join("blocks_atlas.png")).unwrap();
        assert_eq!(&back, m.get(AtlasKind::Blocks).image());
    }

    #[test]
    fn dynamic_update_marks_dirty_and_repacks() {
        let mut m = AtlasManager::new(None).unwrap();
        let g0 = m.get(AtlasKind::Blocks).generation();
        assert!(m.animate(1.0));
        let blocks = m.get_mut(AtlasKind::Blocks);
        assert_eq!(blocks.generation(), g0, "same-size update must not repack");
        assert_eq!(blocks.take_dirty().len(), 1);
        blocks.update_sprite(0, Image::new(32, 32)).unwrap();
        assert_eq!(blocks.generation(), g0 + 1, "resized sprite must repack");
        assert_eq!(blocks.rect(0).w, 32);
    }

    #[test]
    fn names_resolve() {
        let m = AtlasManager::new(None).unwrap();
        let gui = m.get(AtlasKind::Gui);
        assert_eq!(gui.id("logo"), Some(procedural::gui::LOGO as usize));
    }
}

#[cfg(test)]
mod pack_tests {
    use super::*;

    #[test]
    fn hd_packs_build() {
        for (id, _, f) in crate::packs::BUILTIN {
            let t = std::time::Instant::now();
            let mut m = AtlasManager::load(id, None, None).unwrap();
            let b = m.get(AtlasKind::Blocks);
            assert_eq!(b.sprites[crate::procedural::tiles::STONE as usize].1.width, 16 * f);
            assert!(b.image().width <= 8192, "{id}: atlas {}", b.image().width);
            eprintln!("{id}: {:?} atlas {}x{}", t.elapsed(), b.image().width, b.image().height);
            assert!(m.animate(0.5) || m.animate(1.0));
        }
    }
}

