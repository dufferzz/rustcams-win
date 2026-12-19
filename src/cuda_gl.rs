//! NVDEC GPU display: CUDA frames → OpenGL textures, no CPU pixel roundtrip.
//!
//! Used only when Settings / `RUSTCAMS_DECODE` select NVDEC and CUDA–GL interop
//! succeeds. Software and Auto hardware keep the CPU RGBA upload path.

use anyhow::{anyhow, Context, Result};
use eframe::egui::Color32;
use glow::HasContext;
use gstreamer as gst;
use gstreamer::glib::translate::ToGlibPtr;
use libloading::Library;
use parking_lot::Mutex;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tracing::{info, warn};

const GST_MAP_READ: u32 = 1;
const GST_MAP_FLAG_LAST: u32 = 1 << 16;
const GST_MAP_CUDA: u32 = GST_MAP_FLAG_LAST << 1;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const CU_MEMORYTYPE_DEVICE: u32 = 0x02;
const CU_MEMORYTYPE_ARRAY: u32 = 0x03;
const CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD: u32 = 0x02;

static ENABLED: AtomicBool = AtomicBool::new(false);
static PROBED: AtomicBool = AtomicBool::new(false);

type CuResult = i32;
type CuDevice = i32;
type CuContext = *mut c_void;
type CuDevicePtr = u64;
type CuArray = *mut c_void;
type CuGraphicsResource = *mut c_void;
type CuStream = *mut c_void;

#[repr(C)]
struct CuMemcpy2D {
    src_x_in_bytes: usize,
    src_y: usize,
    src_memory_type: u32,
    src_host: *const c_void,
    src_device: CuDevicePtr,
    src_array: CuArray,
    src_pitch: usize,
    dst_x_in_bytes: usize,
    dst_y: usize,
    dst_memory_type: u32,
    dst_host: *mut c_void,
    dst_device: CuDevicePtr,
    dst_array: CuArray,
    dst_pitch: usize,
    width_in_bytes: usize,
    height: usize,
}

struct CudaDriver {
    _lib: Library,
    cu_init: unsafe extern "C" fn(u32) -> CuResult,
    cu_device_get: unsafe extern "C" fn(*mut CuDevice, i32) -> CuResult,
    cu_device_primary_ctx_retain: unsafe extern "C" fn(*mut CuContext, CuDevice) -> CuResult,
    cu_ctx_push_current: unsafe extern "C" fn(CuContext) -> CuResult,
    cu_ctx_pop_current: unsafe extern "C" fn(*mut CuContext) -> CuResult,
    cu_graphics_gl_register_image:
        unsafe extern "C" fn(*mut CuGraphicsResource, u32, u32, u32) -> CuResult,
    cu_graphics_unregister_resource: unsafe extern "C" fn(CuGraphicsResource) -> CuResult,
    cu_graphics_map_resources:
        unsafe extern "C" fn(i32, *mut CuGraphicsResource, CuStream) -> CuResult,
    cu_graphics_unmap_resources:
        unsafe extern "C" fn(i32, *mut CuGraphicsResource, CuStream) -> CuResult,
    cu_graphics_sub_resource_get_mapped_array:
        unsafe extern "C" fn(*mut CuArray, CuGraphicsResource, u32, u32) -> CuResult,
    cu_memcpy_2d: unsafe extern "C" fn(*const CuMemcpy2D) -> CuResult,
}

struct GstCuda {
    _lib: Library,
    is_cuda_memory: unsafe extern "C" fn(*mut gst::ffi::GstMemory) -> i32,
    context_push: unsafe extern "C" fn(*mut c_void) -> i32,
    context_pop: unsafe extern "C" fn(*mut CuContext) -> i32,
}

#[repr(C)]
struct GstCudaMemoryHead {
    mem: gst::ffi::GstMemory,
    context: *mut c_void,
}

struct DrawState {
    program: glow::Program,
    vao: glow::VertexArray,
    _vbo: glow::Buffer,
    u_tex: glow::UniformLocation,
    u_tint: glow::UniformLocation,
}

static DRIVER: OnceLock<Option<CudaDriver>> = OnceLock::new();
static GST_CUDA: OnceLock<Option<GstCuda>> = OnceLock::new();
static DRAW: Mutex<Option<DrawState>> = Mutex::new(None);

/// Per-camera OpenGL texture that receives CUDA frames.
pub struct GpuTexture {
    pub texture: glow::Texture,
    pub width: u32,
    pub height: u32,
    resource: CuGraphicsResource,
    cuda_ctx: usize,
}

impl GpuTexture {
    pub fn cuda_ctx(&self) -> usize {
        self.cuda_ctx
    }
}

unsafe impl Send for GpuTexture {}
unsafe impl Sync for GpuTexture {}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub fn probed() -> bool {
    PROBED.load(Ordering::Acquire)
}

/// Probe CUDA–GL interop on the UI thread while the eframe GL context is current.
pub fn probe(gl: &glow::Context) -> bool {
    if PROBED.load(Ordering::Acquire) {
        return enabled();
    }
    let ok = probe_inner(gl);
    ENABLED.store(ok, Ordering::Release);
    PROBED.store(true, Ordering::Release);
    if ok {
        info!("CUDA–GL interop ready — NVDEC will display GPU textures");
    } else {
        info!("CUDA–GL interop unavailable — NVDEC display stays on the CPU upload path");
    }
    ok
}

fn probe_inner(gl: &glow::Context) -> bool {
    let Some(driver) = driver() else {
        return false;
    };
    if gst_cuda().is_none() {
        return false;
    }
    unsafe {
        if (driver.cu_init)(0) != 0 {
            return false;
        }
        let mut device = 0;
        if (driver.cu_device_get)(&mut device, 0) != 0 {
            return false;
        }
        let mut ctx = std::ptr::null_mut();
        if (driver.cu_device_primary_ctx_retain)(&mut ctx, device) != 0 {
            return false;
        }
        if (driver.cu_ctx_push_current)(ctx) != 0 {
            return false;
        }
        let tex = match gl.create_texture() {
            Ok(t) => t,
            Err(_) => {
                let mut popped = std::ptr::null_mut();
                let _ = (driver.cu_ctx_pop_current)(&mut popped);
                return false;
            }
        };
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::NEAREST as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MAG_FILTER,
            glow::NEAREST as i32,
        );
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA as i32,
            2,
            2,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        let mut resource = std::ptr::null_mut();
        let registered = (driver.cu_graphics_gl_register_image)(
            &mut resource,
            tex.0.get(),
            GL_TEXTURE_2D,
            CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD,
        ) == 0;
        if registered {
            let _ = (driver.cu_graphics_unregister_resource)(resource);
        }
        gl.delete_texture(tex);
        let mut popped = std::ptr::null_mut();
        let _ = (driver.cu_ctx_pop_current)(&mut popped);
        registered
    }
}

fn gst_context_from_buffer(buffer: &gst::Buffer) -> Result<*mut c_void> {
    let gst_cuda = gst_cuda().ok_or_else(|| anyhow!("gstcuda unavailable"))?;
    unsafe {
        let mem = gst::ffi::gst_buffer_peek_memory(buffer.as_mut_ptr(), 0);
        if mem.is_null() || (gst_cuda.is_cuda_memory)(mem) == 0 {
            return Err(anyhow!("appsink buffer is not CUDA memory"));
        }
        let cuda_mem = mem as *mut GstCudaMemoryHead;
        let cuda_ctx = (*cuda_mem).context;
        if cuda_ctx.is_null() {
            return Err(anyhow!("CUDA memory has no context"));
        }
        Ok(cuda_ctx)
    }
}

fn push_gst_context(ctx: *mut c_void) -> Result<()> {
    let gst_cuda = gst_cuda().ok_or_else(|| anyhow!("gstcuda unavailable"))?;
    unsafe {
        if ctx.is_null() || (gst_cuda.context_push)(ctx) == 0 {
            return Err(anyhow!("CUDA context push failed"));
        }
    }
    Ok(())
}

fn pop_gst_context() {
    if let Some(gst_cuda) = gst_cuda() {
        unsafe {
            let mut popped = std::ptr::null_mut();
            let _ = (gst_cuda.context_pop)(&mut popped);
        }
    }
}

pub fn buffer_cuda_ctx(buffer: &gst::Buffer) -> Result<usize> {
    gst_context_from_buffer(buffer).map(|ctx| ctx as usize)
}

pub fn create_texture(
    gl: &glow::Context,
    width: u32,
    height: u32,
    nearest: bool,
    buffer: &gst::Buffer,
) -> Result<GpuTexture> {
    let driver = driver().ok_or_else(|| anyhow!("CUDA driver unavailable"))?;
    // Register in the same GStreamer CUDA context that owns the frames so
    // later map/copy calls see a valid graphics resource.
    let cuda_ctx = gst_context_from_buffer(buffer)?;
    push_gst_context(cuda_ctx)?;
    unsafe {
        let texture = match gl.create_texture() {
            Ok(texture) => texture,
            Err(err) => {
                pop_gst_context();
                return Err(anyhow!("create GL texture: {err}"));
            }
        };
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        let filter = if nearest {
            glow::NEAREST
        } else {
            glow::LINEAR
        };
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter as i32);
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_S,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_T,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA as i32,
            width as i32,
            height as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        let mut resource = std::ptr::null_mut();
        let rc = (driver.cu_graphics_gl_register_image)(
            &mut resource,
            texture.0.get(),
            GL_TEXTURE_2D,
            CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD,
        );
        if rc != 0 {
            gl.delete_texture(texture);
            pop_gst_context();
            return Err(anyhow!("cuGraphicsGLRegisterImage failed ({rc})"));
        }
        pop_gst_context();
        // Keep the GstCudaContext alive until this texture is unregistered.
        gst::glib::gobject_ffi::g_object_ref(cuda_ctx as *mut gst::glib::gobject_ffi::GObject);
        Ok(GpuTexture {
            texture,
            width,
            height,
            resource,
            cuda_ctx: cuda_ctx as usize,
        })
    }
}

pub fn destroy_texture(gl: &glow::Context, tex: GpuTexture) {
    let pushed = push_gst_context(tex.cuda_ctx as *mut c_void).is_ok();
    if pushed {
        if let Some(driver) = driver() {
            unsafe {
                let _ = (driver.cu_graphics_unregister_resource)(tex.resource);
            }
        }
        pop_gst_context();
    }
    unsafe {
        gst::glib::gobject_ffi::g_object_unref(tex.cuda_ctx as *mut gst::glib::gobject_ffi::GObject);
        gl.delete_texture(tex.texture);
    }
}

/// Copy a mapped CUDA RGBA buffer into `tex`. GL context must be current.
pub fn copy_cuda_buffer(
    tex: &GpuTexture,
    buffer: &gst::Buffer,
    caps: &gst::Caps,
) -> Result<()> {
    let driver = driver().ok_or_else(|| anyhow!("CUDA driver unavailable"))?;
    let gst_cuda = gst_cuda().ok_or_else(|| anyhow!("gstcuda unavailable"))?;
    let info = gstreamer_video::VideoInfo::from_caps(caps).context("CUDA caps")?;
    unsafe {
        let mem = gst::ffi::gst_buffer_peek_memory(buffer.as_mut_ptr(), 0);
        if mem.is_null() || (gst_cuda.is_cuda_memory)(mem) == 0 {
            return Err(anyhow!("appsink buffer is not CUDA memory"));
        }
        let cuda_mem = mem as *mut GstCudaMemoryHead;
        let cuda_ctx = (*cuda_mem).context;
        if cuda_ctx.is_null() || (gst_cuda.context_push)(cuda_ctx) == 0 {
            return Err(anyhow!("CUDA context push failed"));
        }

        let mut frame = std::mem::MaybeUninit::<gstreamer_video::ffi::GstVideoFrame>::uninit();
        let mapped = gstreamer_video::ffi::gst_video_frame_map(
            frame.as_mut_ptr(),
            info.to_glib_none().0,
            buffer.as_mut_ptr(),
            (GST_MAP_READ | GST_MAP_CUDA) as gst::ffi::GstMapFlags,
        );
        if mapped == 0 {
            let mut popped = std::ptr::null_mut();
            let _ = (gst_cuda.context_pop)(&mut popped);
            return Err(anyhow!("CUDA video frame map failed"));
        }
        let frame = frame.assume_init();
        let src_ptr = frame.data[0] as CuDevicePtr;
        let src_pitch = frame.info.stride[0].max(0) as usize;
        let width = info.width() as usize;
        let height = info.height() as usize;
        let width_in_bytes = width.saturating_mul(4);
        if src_ptr == 0 || src_pitch < width_in_bytes || tex.width != info.width() || tex.height != info.height()
        {
            gstreamer_video::ffi::gst_video_frame_unmap(
                &frame as *const _ as *mut _,
            );
            let mut popped = std::ptr::null_mut();
            let _ = (gst_cuda.context_pop)(&mut popped);
            return Err(anyhow!("CUDA frame geometry mismatch"));
        }

        let mut resource = tex.resource;
        let mut rc = (driver.cu_graphics_map_resources)(1, &mut resource, std::ptr::null_mut());
        if rc != 0 {
            gstreamer_video::ffi::gst_video_frame_unmap(&frame as *const _ as *mut _);
            let mut popped = std::ptr::null_mut();
            let _ = (gst_cuda.context_pop)(&mut popped);
            return Err(anyhow!("cuGraphicsMapResources failed ({rc})"));
        }
        let mut array = std::ptr::null_mut();
        rc = (driver.cu_graphics_sub_resource_get_mapped_array)(&mut array, tex.resource, 0, 0);
        if rc == 0 {
            let copy = CuMemcpy2D {
                src_x_in_bytes: 0,
                src_y: 0,
                src_memory_type: CU_MEMORYTYPE_DEVICE,
                src_host: std::ptr::null(),
                src_device: src_ptr,
                src_array: std::ptr::null_mut(),
                src_pitch,
                dst_x_in_bytes: 0,
                dst_y: 0,
                dst_memory_type: CU_MEMORYTYPE_ARRAY,
                dst_host: std::ptr::null_mut(),
                dst_device: 0,
                dst_array: array,
                dst_pitch: 0,
                width_in_bytes,
                height,
            };
            rc = (driver.cu_memcpy_2d)(&copy);
        }
        let _ = (driver.cu_graphics_unmap_resources)(1, &mut resource, std::ptr::null_mut());
        gstreamer_video::ffi::gst_video_frame_unmap(&frame as *const _ as *mut _);
        let mut popped = std::ptr::null_mut();
        let _ = (gst_cuda.context_pop)(&mut popped);
        if rc != 0 {
            return Err(anyhow!("CUDA → GL copy failed ({rc})"));
        }
        Ok(())
    }
}

pub fn draw_texture(gl: &glow::Context, texture: glow::Texture, tint: Color32) {
    let mut slot = DRAW.lock();
    if slot.is_none() {
        match compile_draw(gl) {
            Ok(state) => *slot = Some(state),
            Err(err) => {
                warn!(error = %format!("{err:#}"), "GPU display shader failed");
                return;
            }
        }
    }
    let Some(state) = slot.as_ref() else {
        return;
    };
    unsafe {
        gl.use_program(Some(state.program));
        gl.bind_vertex_array(Some(state.vao));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.uniform_1_i32(Some(&state.u_tex), 0);
        gl.uniform_4_f32(
            Some(&state.u_tint),
            tint.r() as f32 / 255.0,
            tint.g() as f32 / 255.0,
            tint.b() as f32 / 255.0,
            tint.a() as f32 / 255.0,
        );
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        gl.bind_vertex_array(None);
        gl.use_program(None);
    }
}

fn compile_draw(gl: &glow::Context) -> Result<DrawState> {
    unsafe {
        let vs = compile_shader(
            gl,
            glow::VERTEX_SHADER,
            r#"#version 140
in vec2 a_pos;
in vec2 a_uv;
out vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#,
        )?;
        let fs = compile_shader(
            gl,
            glow::FRAGMENT_SHADER,
            r#"#version 140
in vec2 v_uv;
uniform sampler2D u_tex;
uniform vec4 u_tint;
out vec4 o_color;
void main() {
    o_color = texture(u_tex, v_uv) * u_tint;
}
"#,
        )?;
        let program = gl
            .create_program()
            .map_err(|err| anyhow!("create program: {err}"))?;
        gl.attach_shader(program, vs);
        gl.attach_shader(program, fs);
        gl.bind_attrib_location(program, 0, "a_pos");
        gl.bind_attrib_location(program, 1, "a_uv");
        gl.link_program(program);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(anyhow!("link GPU display program: {log}"));
        }
        let u_tex = gl
            .get_uniform_location(program, "u_tex")
            .ok_or_else(|| anyhow!("u_tex missing"))?;
        let u_tint = gl
            .get_uniform_location(program, "u_tint")
            .ok_or_else(|| anyhow!("u_tint missing"))?;
        // Clip-space quad. V is flipped because GL texture origin is bottom-left
        // while decoded frames are top-left.
        #[rustfmt::skip]
        let verts: [f32; 16] = [
            -1.0, -1.0, 0.0, 1.0,
             1.0, -1.0, 1.0, 1.0,
            -1.0,  1.0, 0.0, 0.0,
             1.0,  1.0, 1.0, 0.0,
        ];
        let vao = gl
            .create_vertex_array()
            .map_err(|err| anyhow!("create VAO: {err}"))?;
        let vbo = gl
            .create_buffer()
            .map_err(|err| anyhow!("create VBO: {err}"))?;
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(
            glow::ARRAY_BUFFER,
            bytemuck_f32(&verts),
            glow::STATIC_DRAW,
        );
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 16, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 16, 8);
        gl.bind_vertex_array(None);
        Ok(DrawState {
            program,
            vao,
            _vbo: vbo,
            u_tex,
            u_tint,
        })
    }
}

fn compile_shader(gl: &glow::Context, kind: u32, src: &str) -> Result<glow::Shader> {
    unsafe {
        let shader = gl
            .create_shader(kind)
            .map_err(|err| anyhow!("create shader: {err}"))?;
        gl.shader_source(shader, src);
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let log = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            return Err(anyhow!("compile shader: {log}"));
        }
        Ok(shader)
    }
}

fn bytemuck_f32(v: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)) }
}

fn driver() -> Option<&'static CudaDriver> {
    DRIVER.get_or_init(load_driver).as_ref()
}

fn gst_cuda() -> Option<&'static GstCuda> {
    GST_CUDA.get_or_init(load_gst_cuda).as_ref()
}

fn load_driver() -> Option<CudaDriver> {
    let names: &[&str] = if cfg!(windows) {
        &["nvcuda.dll"]
    } else {
        &["libcuda.so.1", "libcuda.so"]
    };
    let lib = names.iter().find_map(|name| unsafe { Library::new(name).ok() })?;
    unsafe {
        Some(CudaDriver {
            cu_init: *lib.get(b"cuInit").ok()?,
            cu_device_get: *lib.get(b"cuDeviceGet").ok()?,
            cu_device_primary_ctx_retain: *lib.get(b"cuDevicePrimaryCtxRetain").ok()?,
            cu_ctx_push_current: *lib.get(b"cuCtxPushCurrent_v2")
                .or_else(|_| lib.get(b"cuCtxPushCurrent"))
                .ok()?,
            cu_ctx_pop_current: *lib.get(b"cuCtxPopCurrent_v2")
                .or_else(|_| lib.get(b"cuCtxPopCurrent"))
                .ok()?,
            cu_graphics_gl_register_image: *lib.get(b"cuGraphicsGLRegisterImage").ok()?,
            cu_graphics_unregister_resource: *lib.get(b"cuGraphicsUnregisterResource").ok()?,
            cu_graphics_map_resources: *lib.get(b"cuGraphicsMapResources").ok()?,
            cu_graphics_unmap_resources: *lib.get(b"cuGraphicsUnmapResources").ok()?,
            cu_graphics_sub_resource_get_mapped_array: *lib
                .get(b"cuGraphicsSubResourceGetMappedArray")
                .ok()?,
            cu_memcpy_2d: *lib.get(b"cuMemcpy2D_v2").or_else(|_| lib.get(b"cuMemcpy2D")).ok()?,
            _lib: lib,
        })
    }
}

fn load_gst_cuda() -> Option<GstCuda> {
    let names: &[&str] = if cfg!(windows) {
        &["gstcuda-1.0-0.dll"]
    } else {
        &["libgstcuda-1.0.so.0", "libgstcuda-1.0.so"]
    };
    let lib = names.iter().find_map(|name| unsafe { Library::new(name).ok() })?;
    unsafe {
        Some(GstCuda {
            is_cuda_memory: *lib.get(b"gst_is_cuda_memory").ok()?,
            context_push: *lib.get(b"gst_cuda_context_push").ok()?,
            context_pop: *lib.get(b"gst_cuda_context_pop").ok()?,
            _lib: lib,
        })
    }
}

/// True when this sample's caps advertise CUDA memory.
pub fn caps_are_cuda(caps: &gst::CapsRef) -> bool {
    caps.features(0)
        .map(|f| f.contains("memory:CUDAMemory"))
        .unwrap_or(false)
}

pub fn paint_callback(
    texture: glow::Texture,
    tint: Color32,
) -> Arc<egui_glow::CallbackFn> {
    Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
        draw_texture(painter.gl(), texture, tint);
    }))
}
