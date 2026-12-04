use cosmic_text::{
    Action, Attrs, Buffer, CacheKey, Edit, Editor, FontSystem, Metrics, Motion, Shaping,
    SwashCache, SwashContent,
};
use om_layout::{Size, TextMeasure};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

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
    /// 网格坐标允许小数：高分辨率排版再除回世界尺寸后，位置不能取整抖一下
    pub x: f32,
    pub y: f32,
    /// 该字形在原文本里的起始字节偏移；渲染层据此查富文本 run 的样式（M13-02）。
    pub start: usize,
}

#[derive(Clone, Debug)]
pub struct TextLayout {
    pub size: Size,
    pub glyphs: Vec<PositionedGlyph>,
    /// 排版时按多少倍分辨率栅格化：1.0 = 基础字号；放大视图时更高，绘制端按它缩放字形贴图。
    pub raster: f32,
}

#[derive(Clone, Debug)]
pub struct RasterGlyph {
    pub generation: u64,
    pub cache_key: CacheKey,
    pub x: f32,
    pub y: f32,
    pub width: u32,
    pub height: u32,
    pub alpha: Arc<Vec<u8>>,
    /// 原文本字节偏移，渲染层用来匹配富文本样式。
    pub start: usize,
    /// 该字形贴图相对世界坐标的放大倍率：绘制宽高要用 `width / raster`。
    pub raster: f32,
}

/// 一份已栅格化的字形像素：按 `cache_key` 缓存，渲染层共享引用而不是每帧重新拷贝。
#[derive(Clone)]
struct CachedGlyph {
    alpha: Arc<Vec<u8>>,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

/// 排版缓存上限：2 万节点的文档标题几乎个个不同，缓存没有上限就等于内存只涨不落。
const LAYOUT_CACHE_LIMIT: usize = 4096;
/// 到期时一次淘汰多少条（按最近使用时间从旧到新）。
const LAYOUT_CACHE_EVICT: usize = 1024;
/// 栅格化字形缓存上限：超了直接清空，下一帧只重算看得见的那几个字形。
const GLYPH_CACHE_LIMIT: usize = 16384;

struct LayoutEntry {
    layout: Arc<TextLayout>,
    /// 最近一次命中的时刻（`clock` 单调递增），淘汰时按它排新旧。
    used: u64,
}

pub struct TextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
    layouts: HashMap<LayoutKey, LayoutEntry>,
    glyphs: HashMap<CacheKey, CachedGlyph>,
    generation: u64,
    clock: u64,
    layout_limit: usize,
    glyph_limit: usize,
    layout_evictions: u64,
}

/// 字体快照：大文档在后台线程排版时用它重建引擎，保证与主线程量出来的尺寸一致。
/// 可克隆：冷启动把测量切成多线程时，每个线程各拿一份。
#[derive(Clone)]
pub struct FontSnapshot {
    database: fontdb::Database,
    locale: String,
}

impl TextEngine {
    /// 复制当前字体库与语言，供另一线程重建 `TextEngine`。
    pub fn font_snapshot(&self) -> FontSnapshot {
        FontSnapshot {
            database: self.font_system.db().clone(),
            locale: self.font_system.locale().to_owned(),
        }
    }

    /// 用字体快照重建引擎（后台排版用，缓存为空）。
    pub fn from_snapshot(snapshot: FontSnapshot) -> Self {
        let font_system = FontSystem::new_with_locale_and_db(snapshot.locale, snapshot.database);
        Self::with_font_system(font_system)
    }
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
            glyphs: HashMap::new(),
            generation: 0,
            clock: 0,
            layout_limit: LAYOUT_CACHE_LIMIT,
            glyph_limit: GLYPH_CACHE_LIMIT,
            layout_evictions: 0,
        }
    }

    pub fn install_font_system(&mut self, font_system: FontSystem) {
        self.font_system = font_system;
        self.swash_cache = SwashCache::new();
        self.layouts.clear();
        self.glyphs.clear();
        self.generation += 1;
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn cached_layout_count(&self) -> usize {
        self.layouts.len()
    }

    pub fn cached_glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    /// 排版缓存因超限被淘汰的次数（每次淘汰一批）。
    pub fn layout_eviction_count(&self) -> u64 {
        self.layout_evictions
    }

    pub fn font_face_count(&self) -> usize {
        self.font_system.db().len()
    }

    pub fn layout(&mut self, text: &str, max_width: f32) -> Arc<TextLayout> {
        self.layout_scaled(text, max_width, 1.0)
    }

    /// 按 `scale` 放大字号后再排版，供 2x/3x 位图导出保持文字锐利。
    ///
    /// 返回 `Arc`：排版结果按「文本 + 宽度 + 字号」缓存，调用方只共享引用，
    /// 不再每次深拷贝字形列表（2 万节点一帧能省下几 MB 拷贝）。
    pub fn layout_scaled(&mut self, text: &str, max_width: f32, scale: f32) -> Arc<TextLayout> {
        self.layout_hi(text, max_width, scale, 1.0)
    }

    /// 世界尺寸仍按 `scale`，但字形按 `scale * raster` 的像素密度栅格化。
    ///
    /// 视图放大到 200% 时如果还用 1x 贴图，字形会被顶点放大拉伸成糊块；
    /// 这里把字号按 raster 提高、再把排版坐标除回去，几何位置不变、贴图更清晰。
    pub fn layout_hi(
        &mut self,
        text: &str,
        max_width: f32,
        scale: f32,
        raster: f32,
    ) -> Arc<TextLayout> {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let raster = if raster > 0.0 { raster } else { 1.0 };
        let key = LayoutKey {
            text: text.to_owned(),
            max_width_bits: max_width.to_bits(),
            font_size_bits: (FONT_SIZE * scale * raster).to_bits(),
        };
        self.clock = self.clock.wrapping_add(1);
        let now = self.clock;
        if let Some(entry) = self.layouts.get_mut(&key) {
            entry.used = now;
            return Arc::clone(&entry.layout);
        }
        let layout = Arc::new(self.build_layout(text, max_width, scale, raster));
        self.layouts.insert(
            key,
            LayoutEntry {
                layout: Arc::clone(&layout),
                used: now,
            },
        );
        self.evict_layouts();
        layout
    }

    /// 超上限时按最近使用时间淘汰最旧的一批：留着刚看过的、丢掉早就翻过去的。
    fn evict_layouts(&mut self) {
        if self.layouts.len() <= self.layout_limit {
            return;
        }
        let surplus = self.layouts.len().saturating_sub(self.layout_limit);
        // 一次最多淘汰半张表：既不为了让出一条就把刚排好的全清掉，也能保证退回上限以内
        let victims = LAYOUT_CACHE_EVICT.min(self.layouts.len() / 2).max(surplus);
        let mut ages: Vec<(u64, LayoutKey)> = self
            .layouts
            .iter()
            .map(|(key, entry)| (entry.used, key.clone()))
            .collect();
        ages.sort_by_key(|(used, _)| *used);
        for (_, key) in ages.into_iter().take(victims) {
            self.layouts.remove(&key);
        }
        self.layout_evictions += 1;
    }

    fn build_layout(&mut self, text: &str, max_width: f32, scale: f32, raster: f32) -> TextLayout {
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(FONT_SIZE * scale * raster, LINE_HEIGHT * scale * raster),
        );
        buffer.set_size(Some(max_width * raster), None);
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut width: f32 = 0.0;
        let mut height = LINE_HEIGHT * scale * raster;
        let mut glyphs = Vec::new();
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            height = height.max(run.line_top + run.line_height);
            for glyph in run.glyphs {
                let physical = glyph.physical((0.0, run.line_y), 1.0);
                glyphs.push(PositionedGlyph {
                    cache_key: physical.cache_key,
                    x: physical.x as f32 / raster,
                    y: physical.y as f32 / raster,
                    start: glyph.start,
                });
            }
        }
        TextLayout {
            // 排版按 raster 放大了字号，世界尺寸要除回去，才能和布局层算出的节点尺寸对齐
            size: Size {
                width: width / raster,
                height: height / raster,
            },
            glyphs,
            raster,
        }
    }

    pub fn rasterize(&mut self, layout: &TextLayout) -> Vec<RasterGlyph> {
        let generation = self.generation;
        let mut out = Vec::with_capacity(layout.glyphs.len());
        for glyph in &layout.glyphs {
            let key = glyph.cache_key;
            if !self.glyphs.contains_key(&key) {
                let cached = {
                    let image = self.swash_cache.get_image(&mut self.font_system, key);
                    let Some(image) = image.as_ref() else {
                        continue;
                    };
                    let alpha: Vec<u8> = match image.content {
                        SwashContent::Mask => image.data.clone(),
                        SwashContent::Color => image
                            .data
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|pixel| pixel[3])
                            .collect(),
                        SwashContent::SubpixelMask => continue,
                    };
                    CachedGlyph {
                        alpha: Arc::new(alpha),
                        left: image.placement.left,
                        top: image.placement.top,
                        width: image.placement.width,
                        height: image.placement.height,
                    }
                };
                if self.glyphs.len() >= self.glyph_limit {
                    // 字形像素可以随时重算，清空比逐条淘汰简单；下一帧只会重算看得见的字形
                    self.glyphs.clear();
                }
                self.glyphs.insert(key, cached);
            }
            let Some(cached) = self.glyphs.get(&key) else {
                continue;
            };
            out.push(RasterGlyph {
                generation,
                cache_key: key,
                // `glyph.x/y` 已是世界单位，`cached.left/top` 是高分辨率像素：
                // 必须除回 raster，否则放大时字号贴图被当世界像素叠加，文字逐字错位。
                x: glyph.x + cached.left as f32 / layout.raster,
                y: glyph.y - cached.top as f32 / layout.raster,
                width: cached.width,
                height: cached.height,
                alpha: Arc::clone(&cached.alpha),
                start: glyph.start,
                raster: layout.raster,
            });
        }
        out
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
mod tests;
