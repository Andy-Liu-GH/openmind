//! 字形图集：按 `CacheKey` 聚合格位、脏矩形增量上传、按需扩容，并持有纹理/采样器/绑定组。

use super::*;
use cosmic_text::CacheKey;
use om_text::RasterGlyph;

pub(crate) struct GlyphAtlas {
    /// 图集边长（物理像素）。正常用 `ATLAS_SIZE`，测试可以传一个小尺寸来逼出溢出路径。
    size: u32,
    pixels: Vec<u8>,
    entries: HashMap<(u64, CacheKey), AtlasRegion>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    dirty: Option<DirtyRect>,
    gpu: Option<AtlasGpu>,
    /// 图集写满后整图重建的次数：重建后旧字形的 UV 全部失效，下一帧会按需重新栅格化
    resets: u32,
}

pub(crate) struct AtlasRegion {
    uv: [f32; 4],
}

#[derive(Clone, Copy)]
pub(crate) struct DirtyRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl DirtyRect {
    pub(crate) fn merge(self, x: u32, y: u32, width: u32, height: u32) -> Self {
        let left = self.x.min(x);
        let top = self.y.min(y);
        let right = (self.x + self.width).max(x + width);
        let bottom = (self.y + self.height).max(y + height);
        Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }
}

pub(crate) struct AtlasGpu {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    bind_group: Option<wgpu::BindGroup>,
}

impl GlyphAtlas {
    pub(crate) fn new() -> Self {
        Self::with_size(ATLAS_SIZE)
    }

    pub(crate) fn with_size(size: u32) -> Self {
        let size = size.max(16);
        Self {
            size,
            pixels: vec![0; (size * size * 4) as usize],
            entries: HashMap::new(),
            cursor_x: 1,
            cursor_y: 1,
            row_height: 0,
            dirty: None,
            gpu: None,
            resets: 0,
        }
    }

    /// 图集重建次数（写满时整图清空重排，而不是把新字形丢掉）。
    pub(crate) fn reset_count(&self) -> u32 {
        self.resets
    }

    pub(crate) fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn uv(&self, key: (u64, CacheKey)) -> Option<[f32; 4]> {
        self.entries.get(&key).map(|region| region.uv)
    }

    pub(crate) fn insert_glyphs(&mut self, glyphs: &[RasterGlyph]) {
        for glyph in glyphs {
            self.insert(glyph);
        }
    }

    pub(crate) fn insert(&mut self, glyph: &RasterGlyph) {
        let key = (glyph.generation, glyph.cache_key);
        if self.entries.contains_key(&key) {
            return;
        }
        if glyph.width == 0 || glyph.height == 0 {
            return;
        }
        if glyph.width >= self.size || glyph.height >= self.size {
            // 单个字形比整张图集还大：无论如何放不进去，直接跳过，不触发重建
            return;
        }
        if self.cursor_x + glyph.width + 1 > self.size {
            self.cursor_x = 1;
            self.cursor_y += self.row_height + 1;
            self.row_height = 0;
        }
        if self.cursor_y + glyph.height + 1 > self.size {
            // 图集写满：整图清空重排。旧条目一起失效（UV 会指向已清掉的格子），
            // 下一帧按实际用到的字形重新栅格化补回来——比把新字形静默丢掉强，
            // 否则字会真的一直不显示。
            self.rebuild();
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        for row in 0..glyph.height {
            for column in 0..glyph.width {
                let source = (row * glyph.width + column) as usize;
                let target = (((y + row) * self.size + x + column) * 4) as usize;
                self.pixels[target] = 255;
                self.pixels[target + 1] = 255;
                self.pixels[target + 2] = 255;
                self.pixels[target + 3] = glyph.alpha[source];
            }
        }
        self.cursor_x += glyph.width + 1;
        self.row_height = self.row_height.max(glyph.height);
        self.entries.insert(
            key,
            AtlasRegion {
                uv: [
                    x as f32 / self.size as f32,
                    y as f32 / self.size as f32,
                    glyph.width as f32 / self.size as f32,
                    glyph.height as f32 / self.size as f32,
                ],
            },
        );
        self.dirty = Some(match self.dirty {
            None => DirtyRect {
                x,
                y,
                width: glyph.width,
                height: glyph.height,
            },
            Some(rect) => rect.merge(x, y, glyph.width, glyph.height),
        });
    }

    /// 清空整张图集：像素归零、游标归位、整图标记为脏，让 GPU 端下一帧整体覆盖。
    fn rebuild(&mut self) {
        self.pixels.fill(0);
        self.entries.clear();
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.row_height = 0;
        self.dirty = Some(DirtyRect {
            x: 0,
            y: 0,
            width: self.size,
            height: self.size,
        });
        self.resets += 1;
    }

    pub(crate) fn flush(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<(), String> {
        if self.gpu.is_none() {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("glyph atlas"),
                size: wgpu::Extent3d {
                    width: self.size,
                    height: self.size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("glyph sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            self.gpu = Some(AtlasGpu {
                texture,
                view,
                sampler,
                bind_group: None,
            });
        }

        let Some(dirty) = self.dirty.take() else {
            return Ok(());
        };
        let gpu = self.gpu.as_ref().expect("atlas gpu exists");
        let row_bytes = dirty.width as usize * 4;
        let mut region = Vec::with_capacity(row_bytes * dirty.height as usize);
        for row in 0..dirty.height {
            let start = (((dirty.y + row) * self.size + dirty.x) * 4) as usize;
            region.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: dirty.x,
                    y: dirty.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &region,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(dirty.width * 4),
                rows_per_image: Some(dirty.height),
            },
            wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    pub(crate) fn bind_group(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
    ) -> Result<wgpu::BindGroup, String> {
        let gpu = self
            .gpu
            .as_mut()
            .ok_or_else(|| "atlas not uploaded".to_owned())?;
        if let Some(bind_group) = gpu.bind_group.as_ref() {
            return Ok(bind_group.clone());
        }
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyph atlas"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&gpu.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&gpu.sampler),
                },
            ],
        });
        gpu.bind_group = Some(bind_group.clone());
        Ok(bind_group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn glyph(id: u16, width: u32, height: u32) -> (RasterGlyph, (u64, CacheKey)) {
        let key = CacheKey::new(
            cosmic_text::fontdb::ID::dummy(),
            id,
            18.0,
            (0.0, 0.0),
            cosmic_text::fontdb::Weight::NORMAL,
            cosmic_text::CacheKeyFlags::empty(),
        )
        .0;
        (
            RasterGlyph {
                generation: 0,
                cache_key: key,
                x: 0.0,
                y: 0.0,
                width,
                height,
                alpha: Arc::new(vec![200; (width * height) as usize]),
                start: 0,
                raster: 1.0,
            },
            (0, key),
        )
    }

    #[test]
    fn full_atlas_rebuilds_instead_of_dropping_glyphs() {
        let mut atlas = GlyphAtlas::with_size(32);
        let mut last_key = (
            0,
            CacheKey::new(
                cosmic_text::fontdb::ID::dummy(),
                0,
                18.0,
                (0.0, 0.0),
                cosmic_text::fontdb::Weight::NORMAL,
                cosmic_text::CacheKeyFlags::empty(),
            )
            .0,
        );
        for id in 0..40u16 {
            let (raster, key) = glyph(id, 12, 12);
            atlas.insert(&raster);
            last_key = key;
        }
        // 32 的图集装不下 40 个 12x12 字形：必须走整图重建，而不是把后面的字形悄悄丢掉
        assert!(atlas.reset_count() > 0, "图集写满后应该重建");
        assert!(
            atlas.uv(last_key).is_some(),
            "最后插入的字形必须真的落在图集里"
        );
        assert!(atlas.entry_count() > 0);
        assert!(atlas.entry_count() <= 40);
    }

    #[test]
    fn glyph_bigger_than_atlas_is_skipped_without_rebuild() {
        let mut atlas = GlyphAtlas::with_size(32);
        let (raster, key) = glyph(7, 64, 64);
        atlas.insert(&raster);
        assert_eq!(atlas.reset_count(), 0);
        assert_eq!(atlas.entry_count(), 0);
        assert!(atlas.uv(key).is_none());
    }
}
