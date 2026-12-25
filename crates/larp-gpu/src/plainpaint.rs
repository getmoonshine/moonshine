//! Moonshine: `LARP_PAINT=1`, a test of what the materials' pixels cost.
//!
//! The materials (draws to five colour targets and more) cost about 10.8 ms a frame,
//! and next to nothing when they may colour one pixel. As many triangles over as many
//! pixels, with small programs and six textures, cost 1.65 ms on the same card
//! (triangle race 1.0). So `crate::lab` takes turns with:
//!
//! - *plain paint*: each material pipeline has a twin with the same mesh program,
//!   root signature and state, whose pixel program reads nothing. What that saves
//!   is the title's pixel programs, with all they read. (One that throws pixels away
//!   no longer does, so a little more is painted.)
//! - *tiny textures*: the title's programs with a second sampler heap whose samplers
//!   see the smallest copy of a texture alone. What that saves is the reading of
//!   textures from memory. Static samplers and loads without a sampler stay as they
//!   are: the `lab paint:` line says how many draws have such samplers.
//! - the materials left out, for scale.
//!
//! The twins are made on a thread of their own while the title plays; a draw whose
//! twin is missing keeps its program and is counted.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::core::{IUnknown, Interface};

use crate::pipeline::host::FirstBind;

/// Reads nothing and writes 0.5 to every target.
pub(crate) static PLAIN: &[u8] = include_bytes!("plainpaint.dxil");

/// Colour targets from which a draw is a material's, as `crate::lab` tells them.
pub(crate) const MATERIAL_TARGETS: usize = 5;

/// A pipeline's twin that paints plain.
#[derive(Default)]
pub(crate) struct Twin(OnceLock<Option<Made>>);

pub(crate) struct Made {
    pub(crate) pso: ID3D12PipelineState,
    pub(crate) unk: Option<IUnknown>,
    pub(crate) first_bind: FirstBind,
}

impl Made {
    pub(crate) fn new(pso: ID3D12PipelineState) -> Self {
        Made { unk: pso.cast().ok(), pso, first_bind: FirstBind::default() }
    }
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Made {}
// SAFETY: as above.
unsafe impl Sync for Made {}

impl Twin {
    pub(crate) fn made(&self) -> Option<&Made> {
        self.0.get()?.as_ref()
    }
}

/// What a twin is made from.
#[derive(Clone)]
pub(crate) struct Recipe {
    pub(crate) device: ID3D12Device,
    pub(crate) root: ID3D12RootSignature,
    pub(crate) mesh: Vec<u8>,
    pub(crate) blend: D3D12_BLEND_DESC,
    pub(crate) mask: u32,
    pub(crate) raster: D3D12_RASTERIZER_DESC,
    pub(crate) depth: D3D12_DEPTH_STENCIL_DESC1,
    pub(crate) targets: D3D12_RT_FORMAT_ARRAY,
    pub(crate) depth_format: DXGI_FORMAT,
    pub(crate) samples: DXGI_SAMPLE_DESC,
}

// SAFETY: free-threaded objects and plain data.
unsafe impl Send for Recipe {}

static ASKED: AtomicU64 = AtomicU64::new(0);
static MADE: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// The twin of a material pipeline, to be made soon.
pub(crate) fn twin(recipe: Recipe) -> Arc<Twin> {
    type Job = (Recipe, Arc<Twin>);
    static JOBS: OnceLock<Option<Mutex<mpsc::Sender<Job>>>> = OnceLock::new();
    let twin = Arc::new(Twin::default());
    let jobs = JOBS.get_or_init(|| {
        let (send, jobs) = mpsc::channel::<Job>();
        std::thread::Builder::new().name("plain paint".into()).spawn(move || {
            for (recipe, twin) in jobs {
                // Nobody else holds it: the title let its pipeline go.
                if Arc::strong_count(&twin) == 1 {
                    continue;
                }
                let made = match make(&recipe, PLAIN) {
                    Ok(pso) => {
                        MADE.fetch_add(1, Relaxed);
                        Some(Made::new(pso))
                    }
                    Err(error) => {
                        if REFUSED.fetch_add(1, Relaxed) < 4 {
                            tracing::warn!(%error, "lab paint: a plain twin was refused, its draws keep their program");
                        }
                        None
                    }
                };
                let _ = twin.0.set(made);
            }
        }).ok().map(|_| Mutex::new(send))
    });
    if let Some(jobs) = jobs {
        ASKED.fetch_add(1, Relaxed);
        let _ = jobs.lock().unwrap_or_else(|e| e.into_inner()).send((recipe, twin.clone()));
    }
    twin
}

/// `r`'s pipeline with another pixel program.
pub(crate) fn make(r: &Recipe, pixel: &[u8]) -> windows::core::Result<ID3D12PipelineState> {
    #[repr(C, align(8))]
    struct Sub<T>(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, T);
    #[repr(C)]
    struct Stream {
        root: Sub<*mut c_void>,
        ms: Sub<D3D12_SHADER_BYTECODE>,
        ps: Sub<D3D12_SHADER_BYTECODE>,
        blend: Sub<D3D12_BLEND_DESC>,
        mask: Sub<u32>,
        raster: Sub<D3D12_RASTERIZER_DESC>,
        depth: Sub<D3D12_DEPTH_STENCIL_DESC1>,
        targets: Sub<D3D12_RT_FORMAT_ARRAY>,
        dsv: Sub<DXGI_FORMAT>,
        samples: Sub<DXGI_SAMPLE_DESC>,
        topology: Sub<D3D12_PRIMITIVE_TOPOLOGY_TYPE>,
    }
    let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
    let mut stream = Stream {
        root: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, r.root.as_raw()),
        ms: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS, code(&r.mesh)),
        ps: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, code(pixel)),
        blend: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, r.blend),
        mask: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK, r.mask),
        raster: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, r.raster),
        depth: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1, r.depth),
        targets: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, r.targets),
        dsv: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT, r.depth_format),
        samples: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC, r.samples),
        topology: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE),
    };
    let desc = D3D12_PIPELINE_STATE_STREAM_DESC {
        SizeInBytes: size_of::<Stream>(),
        pPipelineStateSubobjectStream: std::ptr::from_mut(&mut stream).cast(),
    };
    // SAFETY: whole subobjects that point at data alive over the call.
    unsafe { r.device.cast::<ID3D12Device2>()?.CreatePipelineState(&desc) }
}

/// The CPU ranges of the sampler heaps with a tiny twin: first, end, the twin's first.
static TINY: Mutex<Vec<([usize; 3], ID3D12DescriptorHeap)>> = Mutex::new(Vec::new());

/// A second sampler heap of `size` for the one at `cpu`, every slot the smallest copy's.
pub(crate) fn tiny_heap(device: &ID3D12Device, cpu: usize, step: u32, size: u32, all: &D3D12_SAMPLER_DESC) -> Option<ID3D12DescriptorHeap> {
    if !crate::lab::painting() {
        return None;
    }
    // SAFETY: plain heap creation, and slots of that heap.
    unsafe {
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,
                NumDescriptors: size,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
            .inspect_err(|error| tracing::warn!(%error, "lab paint: no second sampler heap, tiny textures change nothing"))
            .ok()?;
        let first = heap.GetCPUDescriptorHandleForHeapStart().ptr;
        for i in 0..size {
            device.CreateSampler(&tiny(*all), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + (i * step) as usize });
        }
        let mut heaps = TINY.lock().unwrap_or_else(|e| e.into_inner());
        // (One at the same place is a heap that is gone.)
        heaps.retain(|(at, _)| at[0] != cpu);
        heaps.push(([cpu, cpu + (size * step) as usize, first], heap.clone()));
        Some(heap)
    }
}

/// The sampler `desc` was made at `at`: its tiny twin, if that heap has one.
pub(crate) fn also(device: &ID3D12Device, desc: &D3D12_SAMPLER_DESC, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
    if !crate::lab::painting() {
        return;
    }
    let heaps = TINY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(([from, _, to], _)) = heaps.iter().find(|([from, end, _], _)| (*from..*end).contains(&at.ptr)) {
        // SAFETY: the same slot of a heap as large, held by the list.
        unsafe { device.CreateSampler(&tiny(*desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: at.ptr - from + to }) };
    }
}

/// `desc` that sees the smallest copy of a texture alone. One that compares (a
/// shadow's) or sees a single level by its own choice stays.
fn tiny(desc: D3D12_SAMPLER_DESC) -> D3D12_SAMPLER_DESC {
    let compares = desc.Filter.0 >> 7 & 3 == 1;
    if compares || desc.MinLOD >= desc.MaxLOD {
        return desc;
    }
    D3D12_SAMPLER_DESC { MinLOD: 15.0, MaxLOD: f32::MAX, MipLODBias: 0.0, ..desc }
}

/// Pipelines bound for materials in the plain turns: with a twin, without one; in the
/// tiny turns: all, and those with static samplers.
static BINDS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn plain_bind(twin: bool) {
    BINDS[usize::from(!twin)].fetch_add(1, Relaxed);
}

pub(crate) fn tiny_bind(statics: bool) {
    BINDS[2].fetch_add(1, Relaxed);
    BINDS[3].fetch_add(u64::from(statics), Relaxed);
}

/// With the lab's lines: counts since the start.
pub(crate) fn line() {
    let [plain, kept, tiny, statics] = BINDS.each_ref().map(|n| n.load(Relaxed));
    tracing::info!(
        asked = ASKED.load(Relaxed), made = MADE.load(Relaxed), refused = REFUSED.load(Relaxed),
        plain, kept_their_program = kept, tiny, with_static_samplers = statics,
        "lab paint: plain twins of material pipelines; material draws so far in plain turns, and in tiny ones"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tiny_sampler_sees_the_smallest_copy() {
        let desc = D3D12_SAMPLER_DESC { Filter: D3D12_FILTER_ANISOTROPIC, MaxLOD: 16.0, MipLODBias: -1.0, MaxAnisotropy: 16, ..Default::default() };
        let t = tiny(desc);
        assert_eq!((t.MinLOD, t.MipLODBias, t.MaxAnisotropy), (15.0, 0.0, 16));
        assert!(t.MaxLOD > t.MinLOD);
        let shadow = D3D12_SAMPLER_DESC { Filter: D3D12_FILTER_COMPARISON_MIN_MAG_MIP_LINEAR, MaxLOD: 16.0, ..Default::default() };
        assert_eq!(tiny(shadow).MinLOD, 0.0);
        assert_eq!(tiny(D3D12_SAMPLER_DESC::default()).MinLOD, 0.0, "one level only");
    }
}
