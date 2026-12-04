//! WGSL 着色器源码：节点、图片、字形、连线四条管线共用。

pub(crate) const NODE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
struct Instance { rect: vec4<f32>, color: vec4<f32>, color2: vec4<f32>, radius: f32, shape: f32, gradient: f32, p0: f32 };
@group(1) @binding(0) var<storage, read> instances: array<Instance>;
struct VertexOutput {
  @builtin(position) position: vec4<f32>,
  @location(0) local: vec2<f32>,
  @location(1) size: vec2<f32>,
  @location(2) color: vec4<f32>,
  @location(3) radius: f32,
  @location(4) shape: f32,
  @location(5) color2: vec4<f32>,
  @location(6) gradient: f32,
};
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VertexOutput {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let corner = corners[vertex];
  let instance = instances[index];
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(instance.rect.xy + corner * instance.rect.zw), 0.0, 1.0);
  output.local = corner;
  output.size = instance.rect.zw * cam.scale;
  output.color = instance.color;
  output.radius = instance.radius * cam.scale.x;
  output.shape = instance.shape;
  output.color2 = instance.color2;
  output.gradient = instance.gradient;
  return output;
}
fn sd_box(point: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
  let r = min(radius, min(half_size.x, half_size.y));
  let q = abs(point) - (half_size - vec2<f32>(r));
  return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
  let half_size = input.size * 0.5;
  let point = (input.local - vec2<f32>(0.5)) * input.size;
  let shape = u32(input.shape + 0.5);
  var distance: f32;
  if (shape == 2u) {
    // 椭圆：归一化后到单位圆的距离，再按短半轴换回像素
    let normalized = point / max(half_size, vec2<f32>(1.0));
    distance = (length(normalized) - 1.0) * min(half_size.x, half_size.y);
  } else if (shape == 4u) {
    // 菱形：|x|/a + |y|/b = 1，按到斜边的距离做抗锯齿
    let a = max(half_size.x, 1.0);
    let b = max(half_size.y, 1.0);
    distance = (abs(point.x) * b + abs(point.y) * a - a * b) / sqrt(a * a + b * b);
  } else if (shape == 5u) {
    // 下划线：只保留底部一条线，radius 当线宽
    let thickness = max(input.radius, 1.0);
    let bar_center = vec2<f32>(0.0, half_size.y - thickness * 0.5);
    let q = abs(point - bar_center) - vec2<f32>(half_size.x, thickness * 0.5);
    distance = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
  } else if (shape == 3u) {
    // 胶囊：圆角半径取短半轴
    distance = sd_box(point, half_size, min(half_size.x, half_size.y));
  } else {
    distance = sd_box(point, half_size, input.radius);
  }
  let alpha = 1.0 - smoothstep(-1.0, 1.0, distance);
  var fill = input.color;
  if (input.gradient > 0.5) {
    // 自上而下线性渐变（批9）：local.y 0 为顶、1 为底
    fill = vec4<f32>(mix(input.color.rgb, input.color2.rgb, input.local.y), input.color.a);
  }
  return vec4<f32>(fill.rgb, fill.a * alpha);
}
"#;

pub(crate) const GLYPH_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
struct Instance { rect: vec4<f32>, uv: vec4<f32>, color: vec4<f32> };
@group(2) @binding(0) var<storage, read> instances: array<Instance>;
struct VertexOutput {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VertexOutput {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let corner = corners[vertex];
  let instance = instances[index];
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(instance.rect.xy + corner * instance.rect.zw), 0.0, 1.0);
  output.uv = instance.uv.xy + corner * instance.uv.zw;
  output.color = instance.color;
  return output;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
  let coverage = textureSample(atlas, atlas_sampler, input.uv).a;
  return vec4<f32>(input.color.rgb, input.color.a * coverage);
}
"#;

pub(crate) const IMAGE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var picture_sampler: sampler;
struct Instance { rect: vec4<f32>, uv: vec4<f32>, color: vec4<f32> };
@group(2) @binding(0) var<storage, read> instances: array<Instance>;
struct VertexOutput {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VertexOutput {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let corner = corners[vertex];
  let instance = instances[index];
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(instance.rect.xy + corner * instance.rect.zw), 0.0, 1.0);
  output.uv = instance.uv.xy + corner * instance.uv.zw;
  output.color = instance.color;
  return output;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
  let sample = textureSample(picture, picture_sampler, input.uv);
  return vec4<f32>(sample.rgb, sample.a * input.color.a);
}
"#;

pub(crate) const EDGE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
struct VertexInput { @location(0) position: vec2<f32>, @location(1) color: vec4<f32> };
struct VertexOutput { @builtin(position) position: vec4<f32>, @location(0) color: vec4<f32> };
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(input.position), 0.0, 1.0);
  output.color = input.color;
  return output;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> { return input.color; }
"#;
