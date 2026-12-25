//! 3D-Darstellung auf der Grafikkarte (OpenGL über egui_glow): Tiefenpuffer, flache Farbflächen und Kanten
//! (kein Glanz, keine Verläufe: je nach Lage der Fläche einer von vier festen Tönen).
//! Dreiecksnetze werden als `MeshData` übergeben und in einem egui-PaintCallback gezeichnet.

use crate::view3d::Cam3;
use eframe::egui::{self, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Helligkeit der Kanten gegenüber der Fläche
const EDGE: f32 = 0.42;

/// Dreiecksnetz mit Normalen und Farben je Ecke
#[derive(Default, Clone)]
pub struct MeshData {
    /// x y z  nx ny nz  r g b a
    pub v: Vec<f32>,
    pub idx: Vec<u32>,
}

impl MeshData {
    pub fn vertex(&mut self, p: [f64; 3], n: [f64; 3], c: [f32; 4]) -> u32 {
        let i = (self.v.len() / 10) as u32;
        self.v.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, n[0] as f32, n[1] as f32, n[2] as f32, c[0], c[1], c[2], c[3]]);
        i
    }
    pub fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.idx.extend_from_slice(&[a, b, c]);
    }
    /// Dreieck mit gemeinsamer (flacher) Normale
    pub fn flat_tri(&mut self, p: [[f64; 3]; 3], n: [f64; 3], c: [f32; 4]) {
        let a = self.vertex(p[0], n, c);
        let b = self.vertex(p[1], n, c);
        let d = self.vertex(p[2], n, c);
        self.tri(a, b, d);
    }
    pub fn flat_quad(&mut self, p: [[f64; 3]; 4], n: [f64; 3], c: [f32; 4]) {
        let a = self.vertex(p[0], n, c);
        let b = self.vertex(p[1], n, c);
        let d = self.vertex(p[2], n, c);
        let e = self.vertex(p[3], n, c);
        self.tri(a, b, d);
        self.tri(a, d, e);
    }
    /// Strich von a nach b in voller Farbe (Breite in Bildpunkten, wird vom Werkstück verdeckt)
    pub fn stroke(&mut self, a: [f64; 3], b: [f64; 3], c: [f32; 4]) {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if l < 1e-9 {
            return;
        }
        let d = [d[0] / l, d[1] / l, d[2] / l];
        let q = |s: f32| [c[0], c[1], c[2], s];
        let v = [self.vertex(a, d, q(2.0)), self.vertex(a, d, q(3.0)), self.vertex(b, d, q(3.0)), self.vertex(b, d, q(2.0))];
        self.tri(v[0], v[1], v[2]);
        self.tri(v[0], v[2], v[3]);
    }
    /// Kante der Fläche mit Farbe c: gleicher Ton, dunkler
    pub fn edge(&mut self, a: [f64; 3], b: [f64; 3], c: [f32; 4]) {
        self.stroke(a, b, [c[0] * EDGE, c[1] * EDGE, c[2] * EDGE, 1.0]);
    }
    pub fn append(&mut self, o: &MeshData) {
        let base = (self.v.len() / 10) as u32;
        self.v.extend_from_slice(&o.v);
        self.idx.extend(o.idx.iter().map(|i| i + base));
    }
    pub fn is_empty(&self) -> bool {
        self.idx.is_empty()
    }
    /// alle Punkte mit f umrechnen (Normalen mit g)
    pub fn transform(&mut self, f: impl Fn([f64; 3]) -> [f64; 3], g: impl Fn([f64; 3]) -> [f64; 3]) {
        for k in 0..self.v.len() / 10 {
            let o = k * 10;
            let p = f([self.v[o] as f64, self.v[o + 1] as f64, self.v[o + 2] as f64]);
            let n = g([self.v[o + 3] as f64, self.v[o + 4] as f64, self.v[o + 5] as f64]);
            self.v[o] = p[0] as f32;
            self.v[o + 1] = p[1] as f32;
            self.v[o + 2] = p[2] as f32;
            self.v[o + 3] = n[0] as f32;
            self.v[o + 4] = n[1] as f32;
            self.v[o + 5] = n[2] as f32;
        }
    }
}

pub fn rgba(c: egui::Color32) -> [f32; 4] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, c.a() as f32 / 255.0]
}

struct Buf {
    vbo: glow::Buffer,
    ebo: glow::Buffer,
    vao: Option<glow::VertexArray>,
    n: i32,
    used: bool,
}

struct Gpu {
    prog: glow::Program,
    u_mvp: Option<glow::UniformLocation>,
    u_nm: Option<glow::UniformLocation>,
    u_px: Option<glow::UniformLocation>,
    a_pos: u32,
    a_nrm: u32,
    a_col: u32,
    bufs: HashMap<usize, (Arc<MeshData>, Buf)>,
}

fn gpu() -> &'static Mutex<Option<Gpu>> {
    static G: OnceLock<Mutex<Option<Gpu>>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(None))
}

unsafe fn compile(gl: &glow::Context) -> Result<Gpu, String> {
    let sv = egui_glow::ShaderVersion::get(gl);
    let new = sv.is_new_shader_interface();
    let head = sv.version_declaration();
    let prec = if sv.is_embedded() { "precision mediump float;\n" } else { "" };
    let (vin, vout, fin) = if new { ("in", "out", "in") } else { ("attribute", "varying", "varying") };
    // Kanten: Deckkraft 2 bzw. 3 = Seite, die Normale ist dann die Richtung der Kante; Breite in Bildpunkten
    let vs = format!(
        "{head}{prec}{vin} vec3 a_pos;\n{vin} vec3 a_nrm;\n{vin} vec4 a_col;\nuniform mat4 u_mvp;\nuniform mat3 u_nm;\nuniform vec2 u_px;\n{vout} vec3 v_n;\n{vout} vec3 v_l;\n{vout} vec4 v_c;\nvoid main() {{\n  gl_Position = u_mvp * vec4(a_pos, 1.0);\n  v_n = u_nm * a_nrm;\n  v_l = u_nm * vec3(0.300, -0.550, 0.779);\n  v_c = a_col;\n  if (a_col.a > 1.5) {{\n    vec2 d = (u_mvp * vec4(a_nrm, 0.0)).xy / u_px;\n    float l = length(d);\n    d = l > 1e-9 ? d / l : vec2(1.0, 0.0);\n    float s = a_col.a > 2.5 ? 1.0 : -1.0;\n    gl_Position.xy += vec2(-d.y, d.x) * s * 0.75 * u_px;\n    gl_Position.z -= 0.00004;\n  }}\n}}\n"
    );
    let frag_out = if new { "out vec4 f_col;\n" } else { "" };
    let set = if new { "f_col" } else { "gl_FragColor" };
    let fs = format!(
        "{head}{prec}{fin} vec3 v_n;\n{fin} vec3 v_l;\n{fin} vec4 v_c;\n{frag_out}void main() {{\n  if (v_c.a > 1.5) {{ {set} = vec4(v_c.rgb, 1.0); return; }}\n  vec3 n = normalize(v_n);\n  if (n.z > 0.0) n = -n;\n  float d = dot(n, normalize(v_l));\n  float t = 0.70 + 0.10 * smoothstep(0.09, 0.11, d) + 0.10 * smoothstep(0.41, 0.43, d) + 0.10 * smoothstep(0.71, 0.73, d);\n  {set} = vec4(v_c.rgb * t, v_c.a);\n}}\n"
    );
    let prog = gl.create_program()?;
    let mut shaders = Vec::new();
    for (ty, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
        let sh = gl.create_shader(ty)?;
        gl.shader_source(sh, &src);
        gl.compile_shader(sh);
        if !gl.get_shader_compile_status(sh) {
            return Err(gl.get_shader_info_log(sh));
        }
        gl.attach_shader(prog, sh);
        shaders.push(sh);
    }
    gl.bind_attrib_location(prog, 0, "a_pos");
    gl.bind_attrib_location(prog, 1, "a_nrm");
    gl.bind_attrib_location(prog, 2, "a_col");
    gl.link_program(prog);
    if !gl.get_program_link_status(prog) {
        return Err(gl.get_program_info_log(prog));
    }
    for sh in shaders {
        gl.detach_shader(prog, sh);
        gl.delete_shader(sh);
    }
    Ok(Gpu {
        u_mvp: gl.get_uniform_location(prog, "u_mvp"),
        u_nm: gl.get_uniform_location(prog, "u_nm"),
        u_px: gl.get_uniform_location(prog, "u_px"),
        prog,
        a_pos: 0,
        a_nrm: 1,
        a_col: 2,
        bufs: HashMap::new(),
    })
}

/// Matrizen aus der Kamera: (mvp spaltenweise, Normalenmatrix spaltenweise)
fn matrices(cam: &Cam3, rect: Rect) -> ([f32; 16], [f32; 9]) {
    let (sy, cy) = cam.yaw.sin_cos();
    let (se, ce) = cam.elev.sin_cos();
    // Zeilen der Drehung (Welt → Ansicht: rechts, oben, Tiefe)
    let r0 = [cy, -sy, 0.0];
    let r1 = [sy * se, cy * se, ce];
    let r2 = [sy * ce, cy * ce, -se];
    let (w, h) = (rect.width() as f64, rect.height() as f64);
    let (sx, syy) = (cam.s * 2.0 / w, cam.s * 2.0 / h);
    let zr = 1.0 / 5000.0;
    let c = cam.c;
    let dot = |r: [f64; 3]| r[0] * c[0] + r[1] * c[1] + r[2] * c[2];
    // Zeilen der Projektionsmatrix
    let m0 = [r0[0] * sx, r0[1] * sx, r0[2] * sx, -dot(r0) * sx + cam.pan.x as f64 * 2.0 / w];
    let m1 = [r1[0] * syy, r1[1] * syy, r1[2] * syy, -dot(r1) * syy - cam.pan.y as f64 * 2.0 / h];
    let m2 = [r2[0] * zr, r2[1] * zr, r2[2] * zr, -dot(r2) * zr];
    let m3 = [0.0, 0.0, 0.0, 1.0];
    let mut mvp = [0f32; 16];
    for col in 0..4 {
        mvp[col * 4] = m0[col] as f32;
        mvp[col * 4 + 1] = m1[col] as f32;
        mvp[col * 4 + 2] = m2[col] as f32;
        mvp[col * 4 + 3] = m3[col] as f32;
    }
    let mut nm = [0f32; 9];
    for col in 0..3 {
        nm[col * 3] = r0[col] as f32;
        nm[col * 3 + 1] = r1[col] as f32;
        nm[col * 3 + 2] = r2[col] as f32;
    }
    (mvp, nm)
}

/// Netze in `rect` zeichnen (mit Tiefenpuffer). Danach gezeichnete egui-Formen liegen darüber.
pub fn paint(painter: &egui::Painter, rect: Rect, cam: &Cam3, meshes: Vec<Arc<MeshData>>) {
    let (mvp, nm) = matrices(cam, rect);
    // ein Bildpunkt in Bildschirm-Koordinaten (−1…1)
    let px = [2.0 / rect.width().max(1.0), 2.0 / rect.height().max(1.0)];
    if uses_wgpu() {
        paint_wgpu(painter, rect, mvp, nm, px, meshes);
        return;
    }
    let cb = egui_glow::CallbackFn::new(move |_info, p| {
        let gl = p.gl();
        let mut guard = gpu().lock().unwrap();
        unsafe {
            if guard.is_none() {
                match compile(gl) {
                    Ok(g) => *guard = Some(g),
                    Err(e) => {
                        eprintln!("3D-Shader: {}", e);
                        return;
                    }
                }
            }
            let g = guard.as_mut().unwrap();
            for b in g.bufs.values_mut() {
                b.1.used = false;
            }
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(g.prog));
            gl.uniform_matrix_4_f32_slice(g.u_mvp.as_ref(), false, &mvp);
            gl.uniform_matrix_3_f32_slice(g.u_nm.as_ref(), false, &nm);
            gl.uniform_2_f32(g.u_px.as_ref(), px[0], px[1]);
            for m in &meshes {
                if m.is_empty() {
                    continue;
                }
                let key = Arc::as_ptr(m) as usize;
                let fresh = !matches!(g.bufs.get(&key), Some((old, _)) if Arc::ptr_eq(old, m));
                if fresh {
                    if let Some((_, old)) = g.bufs.remove(&key) {
                        gl.delete_buffer(old.vbo);
                        gl.delete_buffer(old.ebo);
                        if let Some(v) = old.vao {
                            gl.delete_vertex_array(v);
                        }
                    }
                    let vao = gl.create_vertex_array().ok();
                    if let Some(v) = vao {
                        gl.bind_vertex_array(Some(v));
                    }
                    let vbo = match gl.create_buffer() {
                        Ok(b) => b,
                        Err(_) => continue,
                    };
                    let ebo = match gl.create_buffer() {
                        Ok(b) => b,
                        Err(_) => continue,
                    };
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(&m.v), glow::STATIC_DRAW);
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
                    gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, as_bytes_u32(&m.idx), glow::STATIC_DRAW);
                    if vao.is_some() {
                        set_attribs(gl, g);
                    }
                    g.bufs.insert(key, (m.clone(), Buf { vbo, ebo, vao, n: m.idx.len() as i32, used: true }));
                }
                let (_, b) = g.bufs.get_mut(&key).unwrap();
                b.used = true;
                match b.vao {
                    Some(v) => gl.bind_vertex_array(Some(v)),
                    None => {
                        gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.vbo));
                        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(b.ebo));
                        let (a, bb, c) = (g.a_pos, g.a_nrm, g.a_col);
                        set_attribs_raw(gl, a, bb, c);
                    }
                }
                let n = g.bufs[&key].1.n;
                gl.draw_elements(glow::TRIANGLES, n, glow::UNSIGNED_INT, 0);
            }
            // nicht mehr gebrauchte Puffer freigeben
            let stale: Vec<usize> = g.bufs.iter().filter(|(_, b)| !b.1.used).map(|(k, _)| *k).collect();
            for k in stale {
                if let Some((_, b)) = g.bufs.remove(&k) {
                    gl.delete_buffer(b.vbo);
                    gl.delete_buffer(b.ebo);
                    if let Some(v) = b.vao {
                        gl.delete_vertex_array(v);
                    }
                }
            }
            gl.bind_vertex_array(None);
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(false);
        }
    });
    painter.add(egui::PaintCallback { rect, callback: Arc::new(cb) });
}

unsafe fn set_attribs(gl: &glow::Context, g: &Gpu) {
    set_attribs_raw(gl, g.a_pos, g.a_nrm, g.a_col);
}

unsafe fn set_attribs_raw(gl: &glow::Context, a: u32, b: u32, c: u32) {
    let stride = 40;
    gl.enable_vertex_attrib_array(a);
    gl.vertex_attrib_pointer_f32(a, 3, glow::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(b);
    gl.vertex_attrib_pointer_f32(b, 3, glow::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(c);
    gl.vertex_attrib_pointer_f32(c, 4, glow::FLOAT, false, stride, 24);
}

fn as_bytes(v: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

fn as_bytes_u32(v: &[u32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

// ======================================================================
// Zweiter Weg über wgpu (DirectX 12 / Vulkan). Manche Intel-Treiber zeigen mit OpenGL nur ein
// weißes Fenster – dann zeichnet Chiply über wgpu. Gleiche Netze, gleiche Beleuchtung.
// ======================================================================

use eframe::egui_wgpu::{self, wgpu};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static USE_WGPU: AtomicBool = AtomicBool::new(false);
static FRAME: AtomicU64 = AtomicU64::new(0);

/// Beim Start festlegen, welcher Weg zeichnet
pub fn set_wgpu(on: bool) {
    USE_WGPU.store(on, Ordering::Relaxed);
}

pub fn uses_wgpu() -> bool {
    USE_WGPU.load(Ordering::Relaxed)
}

/// einmal pro Bild aufrufen (zum Aufräumen alter Puffer)
pub fn next_frame() {
    FRAME.fetch_add(1, Ordering::Relaxed);
}

/// Kantenglättung (DirectX/Vulkan): 4 Messpunkte je Bildpunkt, muss zu eframe passen
pub const MSAA: u32 = 4;

const WGSL: &str = r#"
struct U { mvp: mat4x4<f32>, nm0: vec4<f32>, nm1: vec4<f32>, nm2: vec4<f32> };
@group(0) @binding(0) var<uniform> u: U;
struct VO { @builtin(position) pos: vec4<f32>, @location(0) n: vec3<f32>, @location(1) c: vec4<f32>, @location(2) l: vec3<f32> };
@vertex fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) c: vec4<f32>) -> VO {
    var o: VO;
    var g = u.mvp * vec4<f32>(p, 1.0);
    let nm = mat3x3<f32>(u.nm0.xyz, u.nm1.xyz, u.nm2.xyz);
    if (c.a > 1.5) {
        // Kante: n = Richtung, Deckkraft = Seite, Breite in Bildpunkten
        let px = vec2<f32>(u.nm0.w, u.nm1.w);
        var d = (u.mvp * vec4<f32>(n, 0.0)).xy / px;
        let l = length(d);
        if (l > 1e-9) { d = d / l; } else { d = vec2<f32>(1.0, 0.0); }
        let s = select(-1.0, 1.0, c.a > 2.5);
        g = vec4<f32>(g.xy + vec2<f32>(-d.y, d.x) * s * 0.75 * px, g.z - 0.00004, g.w);
    }
    o.pos = vec4<f32>(g.x, g.y, 0.5 * g.z + 0.5 * g.w, g.w);
    o.n = nm * n;
    o.l = nm * vec3<f32>(0.300, -0.550, 0.779);
    o.c = c;
    return o;
}
@fragment fn fs(i: VO) -> @location(0) vec4<f32> {
    if (i.c.a > 1.5) { return vec4<f32>(i.c.rgb, 1.0); }
    var n = normalize(i.n);
    if (n.z > 0.0) { n = -n; }
    let d = dot(n, normalize(i.l));
    let t = 0.70 + 0.10 * smoothstep(0.09, 0.11, d) + 0.10 * smoothstep(0.41, 0.43, d) + 0.10 * smoothstep(0.71, 0.73, d);
    return vec4<f32>(i.c.rgb * t, i.c.a);
}
"#;

struct WMesh {
    src: Arc<MeshData>,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    n: u32,
    frame: u64,
}

struct WSlot {
    ub: wgpu::Buffer,
    bg: wgpu::BindGroup,
    frame: u64,
}

pub struct WgpuRes {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    meshes: HashMap<usize, WMesh>,
    slots: HashMap<[i32; 4], WSlot>,
}

/// Beim Start (wgpu) die Zeichen-Pipeline anlegen
pub fn init_wgpu(rs: &egui_wgpu::RenderState, depth_bits: u8) {
    let dev = &rs.device;
    let module = dev.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("chiply3d"), source: wgpu::ShaderSource::Wgsl(WGSL.into()) });
    let bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("chiply3d"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        }],
    });
    let layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("chiply3d"), bind_group_layouts: &[&bgl], push_constant_ranges: &[] });
    let attrs = [
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
    ];
    let depth = egui_wgpu::depth_format_from_bits(depth_bits, 0).map(|format| wgpu::DepthStencilState {
        format,
        depth_write_enabled: true,
        depth_compare: wgpu::CompareFunction::LessEqual,
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    });
    let pipeline = dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("chiply3d"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout { array_stride: 40, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
        },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: depth,
        multisample: wgpu::MultisampleState { count: MSAA, ..Default::default() },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: rs.target_format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview: None,
        cache: None,
    });
    rs.renderer.write().callback_resources.insert(WgpuRes { pipeline, bgl, meshes: HashMap::new(), slots: HashMap::new() });
}

struct Cb3d {
    key: [i32; 4],
    uniform: Vec<f32>,
    meshes: Vec<Arc<MeshData>>,
}

impl egui_wgpu::CallbackTrait for Cb3d {
    fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, _sd: &egui_wgpu::ScreenDescriptor, _enc: &mut wgpu::CommandEncoder, res: &mut egui_wgpu::CallbackResources) -> Vec<wgpu::CommandBuffer> {
        use wgpu::util::DeviceExt;
        let Some(r) = res.get_mut::<WgpuRes>() else { return Vec::new() };
        let frame = FRAME.load(Ordering::Relaxed);
        // Uniform-Puffer je Ansicht (gleiche Lage → derselbe Puffer)
        let bytes = as_bytes(&self.uniform);
        if let Some(s) = r.slots.get_mut(&self.key) {
            queue.write_buffer(&s.ub, 0, bytes);
            s.frame = frame;
        } else {
            let ub = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("chiply3d_u"), contents: bytes, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("chiply3d"), layout: &r.bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() }] });
            r.slots.insert(self.key, WSlot { ub, bg, frame });
        }
        for m in &self.meshes {
            if m.is_empty() {
                continue;
            }
            let key = Arc::as_ptr(m) as usize;
            let fresh = !matches!(r.meshes.get(&key), Some(w) if Arc::ptr_eq(&w.src, m));
            if fresh {
                let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("chiply3d_v"), contents: as_bytes(&m.v), usage: wgpu::BufferUsages::VERTEX });
                let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("chiply3d_i"), contents: as_bytes_u32(&m.idx), usage: wgpu::BufferUsages::INDEX });
                r.meshes.insert(key, WMesh { src: m.clone(), vb, ib, n: m.idx.len() as u32, frame });
            } else if let Some(w) = r.meshes.get_mut(&key) {
                w.frame = frame;
            }
        }
        // länger nicht gebrauchte Puffer freigeben
        r.meshes.retain(|_, w| frame.saturating_sub(w.frame) < 3);
        r.slots.retain(|_, s| frame.saturating_sub(s.frame) < 120);
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, res: &egui_wgpu::CallbackResources) {
        let Some(r) = res.get::<WgpuRes>() else { return };
        let Some(slot) = r.slots.get(&self.key) else { return };
        pass.set_pipeline(&r.pipeline);
        pass.set_bind_group(0, &slot.bg, &[]);
        for m in &self.meshes {
            if let Some(w) = r.meshes.get(&(Arc::as_ptr(m) as usize)) {
                pass.set_vertex_buffer(0, w.vb.slice(..));
                pass.set_index_buffer(w.ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..w.n, 0, 0..1);
            }
        }
    }
}

fn paint_wgpu(painter: &egui::Painter, rect: Rect, mvp: [f32; 16], nm: [f32; 9], px: [f32; 2], meshes: Vec<Arc<MeshData>>) {
    let mut u = mvp.to_vec();
    for c in 0..3 {
        u.extend_from_slice(&[nm[c * 3], nm[c * 3 + 1], nm[c * 3 + 2], if c < 2 { px[c] } else { 0.0 }]);
    }
    let key = [rect.min.x.round() as i32, rect.min.y.round() as i32, rect.width().round() as i32, rect.height().round() as i32];
    painter.add(egui_wgpu::Callback::new_paint_callback(rect, Cb3d { key, uniform: u, meshes }));
}

/// Gespeicherte Wahl des Zeichenwegs: true = OpenGL, false = DirectX/Vulkan (wgpu).
/// Standard: Windows → DirectX/Vulkan, sonst OpenGL. Testbetrieb: CHIPLY_GRAFIK=opengl|wgpu
pub fn want_opengl() -> bool {
    if let Ok(v) = std::env::var("CHIPLY_GRAFIK") {
        return v.eq_ignore_ascii_case("opengl");
    }
    match grafik_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_lowercase()) {
        Some(s) if s == "opengl" => true,
        Some(s) if s == "wgpu" || s == "directx" => false,
        _ => !cfg!(windows),
    }
}

pub fn save_want_opengl(gl: bool) {
    if let Some(p) = grafik_file() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, if gl { "opengl" } else { "wgpu" });
    }
}

fn grafik_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("SpanCAM").join("grafik.txt"))
}
