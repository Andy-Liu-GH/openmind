use cosmic_text::{
    Action, Attrs, Buffer, CacheKey, Edit, Editor, FontSystem, Metrics, Motion, Shaping,
    SwashCache, SwashContent,
};
use om_layout::{Size, TextMeasure};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};

/// 内置中文字体，供 UI 层（egui）与本模块共用，避免再打包一份字体。
pub const EMBEDDED_FONT: &[u8] = include_bytes!("../assets/NotoSansSC.otf");
const FONT_FAMILY: &str = "Noto Sans SC";
const FONT_SIZE: f32 = 18.0;
const LINE_HEIGHT: f32 = 26.0;

#[derive(Clone, Debug, Hash, Eq, PartialEq)]
struct LayoutKey {
    text: String,
    max_width_bits: u32,
    font_size_bits: u32,
}

#[derive(Clone, Debug)]
pub struct PositionedGlyph {
    pub cache_key: CacheKey,
    pub x: i32,
    pub y: i32,
    /// 该字形在原文本里的起始字节偏移；渲染层据此查富文本 run 的样式（M13-02）。
    pub start: usize,
}

#[derive(Clone, Debug)]
pub struct TextLayout {
    pub size: Size,
    pub glyphs: Vec<PositionedGlyph>,
}

#[derive(Clone, Debug)]
pub struct RasterGlyph {
    pub generation: u64,
    pub cache_key: CacheKey,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
    /// 原文本字节偏移，渲染层用来匹配富文本样式。
    pub start: usize,
}

pub struct TextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
    layouts: HashMap<LayoutKey, TextLayout>,
    generation: u64,
}

impl TextEngine {
    pub fn new_embedded() -> Self {
        Self::with_font_system(embedded_font_system())
    }

    pub fn with_font_system(font_system: FontSystem) -> Self {
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            layouts: HashMap::new(),
            generation: 0,
        }
    }

    pub fn install_font_system(&mut self, font_system: FontSystem) {
        self.font_system = font_system;
        self.swash_cache = SwashCache::new();
        self.layouts.clear();
        self.generation += 1;
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn cached_layout_count(&self) -> usize {
        self.layouts.len()
    }

    pub fn cached_glyph_count(&self) -> usize {
        self.swash_cache.image_cache.len()
    }

    pub fn font_face_count(&self) -> usize {
        self.font_system.db().len()
    }

    pub fn layout(&mut self, text: &str, max_width: f32) -> TextLayout {
        self.layout_scaled(text, max_width, 1.0)
    }

    /// 按 `scale` 放大字号后再排版，供 2x/3x 位图导出保持文字锐利。
    pub fn layout_scaled(&mut self, text: &str, max_width: f32, scale: f32) -> TextLayout {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let key = LayoutKey {
            text: text.to_owned(),
            max_width_bits: max_width.to_bits(),
            font_size_bits: (FONT_SIZE * scale).to_bits(),
        };
        if !self.layouts.contains_key(&key) {
            let layout = self.build_layout(text, max_width, scale);
            self.layouts.insert(key.clone(), layout);
        }
        self.layouts[&key].clone()
    }

    fn build_layout(&mut self, text: &str, max_width: f32, scale: f32) -> TextLayout {
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(FONT_SIZE * scale, LINE_HEIGHT * scale),
        );
        buffer.set_size(Some(max_width), None);
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut width: f32 = 0.0;
        let mut height = LINE_HEIGHT * scale;
        let mut glyphs = Vec::new();
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            height = height.max(run.line_top + run.line_height);
            for glyph in run.glyphs {
                let physical = glyph.physical((0.0, run.line_y), 1.0);
                glyphs.push(PositionedGlyph {
                    cache_key: physical.cache_key,
                    x: physical.x,
                    y: physical.y,
                    start: glyph.start,
                });
            }
        }
        TextLayout {
            size: Size { width, height },
            glyphs,
        }
    }

    pub fn rasterize(&mut self, layout: &TextLayout) -> Vec<RasterGlyph> {
        let generation = self.generation;
        layout
            .glyphs
            .iter()
            .filter_map(|glyph| {
                let image = self
                    .swash_cache
                    .get_image(&mut self.font_system, glyph.cache_key)
                    .as_ref()?;
                let alpha = match image.content {
                    SwashContent::Mask => image.data.clone(),
                    SwashContent::Color => image
                        .data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|pixel| pixel[3])
                        .collect(),
                    SwashContent::SubpixelMask => return None,
                };
                Some(RasterGlyph {
                    generation,
                    cache_key: glyph.cache_key,
                    x: glyph.x + image.placement.left,
                    y: glyph.y - image.placement.top,
                    width: image.placement.width,
                    height: image.placement.height,
                    alpha,
                    start: glyph.start,
                })
            })
            .collect()
    }

    pub fn create_editor(&mut self, text: &str, max_width: f32) -> NodeTextEditor {
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(FONT_SIZE, LINE_HEIGHT));
        buffer.set_size(Some(max_width), None);
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        let mut editor = Editor::new(buffer);
        editor.action(&mut self.font_system, Action::Motion(Motion::BufferEnd));
        NodeTextEditor { inner: editor }
    }

    pub fn edit(&mut self, editor: &mut NodeTextEditor, input: TextInput) {
        let action = match input {
            TextInput::Insert(character) => Action::Insert(character),
            TextInput::Backspace => Action::Backspace,
            TextInput::Delete => Action::Delete,
            TextInput::Newline => Action::Enter,
            TextInput::Left => Action::Motion(Motion::Left),
            TextInput::Right => Action::Motion(Motion::Right),
        };
        editor.inner.action(&mut self.font_system, action);
        editor
            .inner
            .with_buffer_mut(|buffer| buffer.shape_until_scroll(&mut self.font_system, false));
    }
}

impl TextMeasure for TextEngine {
    fn measure(&mut self, text: &str, max_width: f32) -> Size {
        self.layout(text, max_width).size
    }
}

fn embedded_font_system() -> FontSystem {
    let mut database = fontdb::Database::new();
    database.load_font_data(EMBEDDED_FONT.to_vec());
    database.set_sans_serif_family(FONT_FAMILY);
    database.set_serif_family(FONT_FAMILY);
    database.set_monospace_family(FONT_FAMILY);
    FontSystem::new_with_locale_and_db("zh-CN".to_owned(), database)
}

pub fn spawn_system_font_loader() -> Receiver<FontSystem> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(FontSystem::new());
    });
    receiver
}

pub struct NodeTextEditor {
    inner: Editor<'static>,
}

impl NodeTextEditor {
    pub fn text(&self) -> String {
        self.inner.with_buffer(|buffer| {
            buffer
                .lines
                .iter()
                .map(|line| line.text())
                .collect::<Vec<_>>()
                .join("\n")
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextInput {
    Insert(char),
    Backspace,
    Delete,
    Newline,
    Left,
    Right,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_font_shapes_chinese_without_system_scan() {
        let mut text = TextEngine::new_embedded();
        assert_eq!(text.font_face_count(), 1);
        let layout = text.layout("思维导图", 240.0);
        assert!(layout.size.width > 0.0);
        assert_eq!(layout.glyphs.len(), 4);
        let glyphs = text.rasterize(&layout);
        assert_eq!(glyphs.len(), 4);
        assert!(glyphs.iter().all(|glyph| !glyph.alpha.is_empty()));
    }

    #[test]
    fn measurement_cache_is_reused() {
        let mut text = TextEngine::new_embedded();
        let first = text.layout("缓存", 240.0);
        let second = text.layout("缓存", 240.0);
        assert_eq!(text.cached_layout_count(), 1);
        assert_eq!(first.size, second.size);
        text.layout("缓存", 120.0);
        assert_eq!(text.cached_layout_count(), 2);
    }

    #[test]
    fn scaled_layout_enlarges_font_without_losing_glyphs() {
        let mut text = TextEngine::new_embedded();
        let normal = text.layout("导出", 240.0);
        let scaled = text.layout_scaled("导出", 480.0, 2.0);
        assert_eq!(normal.glyphs.len(), scaled.glyphs.len());
        assert!((scaled.size.height - normal.size.height * 2.0).abs() < 0.5);
        assert!(scaled.size.width > normal.size.width * 1.5);
        // 倍率不同不能命中同一份排版缓存
        assert_eq!(text.cached_layout_count(), 2);
    }

    #[test]
    fn replacing_font_system_invalidates_text_and_glyph_caches() {
        let mut text = TextEngine::new_embedded();
        let layout = text.layout("字体切换", 240.0);
        text.rasterize(&layout);
        assert_eq!(text.cached_layout_count(), 1);
        assert!(text.cached_glyph_count() > 0);

        text.install_font_system(embedded_font_system());
        assert_eq!(text.generation(), 1);
        assert_eq!(text.cached_layout_count(), 0);
        assert_eq!(text.cached_glyph_count(), 0);
        assert!(text.layout("字体切换", 240.0).size.width > 0.0);
    }

    #[test]
    fn cosmic_editor_handles_chinese_cursor_and_backspace() {
        let mut text = TextEngine::new_embedded();
        let mut editor = text.create_editor("根", 240.0);
        text.edit(&mut editor, TextInput::Insert('中'));
        text.edit(&mut editor, TextInput::Insert('文'));
        text.edit(&mut editor, TextInput::Left);
        text.edit(&mut editor, TextInput::Backspace);
        assert_eq!(editor.text(), "根文");
        text.edit(&mut editor, TextInput::Right);
        text.edit(&mut editor, TextInput::Newline);
        text.edit(&mut editor, TextInput::Insert('支'));
        assert_eq!(editor.text(), "根文\n支");
    }
}
