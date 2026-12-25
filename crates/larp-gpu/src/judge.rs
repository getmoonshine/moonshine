//! Moonshine: races ways to write the title's heavy compute programs on this card, in the game (`LARP_JUDGE=1`).
//!
//! The translator can write a program in more ways than the one it uses ([`larp_shader::emit::tricks`]). Which is
//! quickest depends on the program and the card, and no one can try hundreds by hand. So, with `crate::trial`'s way of
//! running one dispatch twice on the same data:
//!
//! 1. Look: each program is run against itself, for what it costs a frame and whether its results can be compared.
//! 2. Build: a thread of its own writes the [`HEAVY`] dearest in every way, the usual one too, made anew: all then have
//!    had the same time in the driver.
//! 3. Race: each runs [`HEATS`] times beside the title's own pipeline. One with a value more than 1% off, or any other
//!    bit in what are not floats, is out.
//! 4. Again: the best way of a program and the usual one get [`FINALS`] fresh runs. Of many ways one is always
//!    quickest by luck, so only these are believed.
//!
//! The title's program always runs last, so the picture is the game's. Only the log gets the results.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use larp_shader::emit::{self, HostShader, tricks};
use windows::Win32::Graphics::Direct3D12::*;

use crate::pipeline::Shader;
use crate::pipeline::host::HostPipeline;

/// Programs raced.
const HEAVY: usize = 60;
const HEATS: usize = 6;
const FINALS: usize = 10;
/// The first look ends after this long, and the race once nothing could be run for [`QUIET`].
const LOOK: Duration = Duration::from_secs(100);
const QUIET: Duration = Duration::from_secs(20);
/// A way must be this much quicker for a final.
const WORTH: f64 = 0.97;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_JUDGE").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!(ways = tricks::RACED.len(), "judge: heavy compute programs are written in other ways and raced (LARP_JUDGE=1)");
        }
        on
    })
}

/// A program as it was met.
#[derive(Clone)]
pub(crate) struct Met {
    shader: Arc<Shader>,
    root: ID3D12RootSignature,
    binds: String,
}

pub(crate) fn met(p: &HostPipeline) -> Option<Met> {
    let stage = p.stages.first()?;
    let t = stage.translated();
    (!t.replaced).then(|| Met { shader: stage.shader.clone(), root: p.root.clone(), binds: binds(&t.host) })
}

impl Met {
    /// The program written with `tricks`, in a pipeline that takes the place of the title's (`crate::ownlights`).
    pub(crate) fn twin(&self, tricks: u32) -> Result<ID3D12PipelineState, String> {
        let host = crate::host::host().ok_or("no device")?;
        tricks::reads_gone();
        let made = self.shader.written_with(tricks)?;
        if tricks::reads_gone() == 0 {
            return Err("nothing to change".into());
        }
        if binds(&made) != self.binds {
            return Err("it binds other things than the title's pipeline".into());
        }
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(self.root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: made.dxil.as_ptr().cast(), BytecodeLength: made.dxil.len() },
            ..Default::default()
        };
        // SAFETY: the signature and the code live through the call.
        let pso = unsafe { host.device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) };
        drop(std::mem::ManuallyDrop::into_inner(desc.pRootSignature));
        pso.map_err(|e| format!("D3D12 refuses it: {e}"))
    }
}

/// All a root signature is made from.
fn binds(h: &HostShader) -> String {
    format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        h.user_data, h.samplers, h.root_cbvs, h.root_srvs, h.root_uavs, h.root_indexed_views, h.half_views
    )
}

/// One way of a program.
struct Way {
    tricks: u32,
    pso: ID3D12PipelineState,
    /// Of each run: its time over that of the title's own right behind it.
    heats: Vec<f64>,
    finals: Vec<f64>,
    out: bool,
}

struct Entry {
    program: usize,
    hash: String,
    /// Milliseconds a frame.
    cost: f64,
    ways: Vec<Way>,
}

pub(crate) struct Judge {
    began: Option<Instant>,
    asked: Vec<(usize, String, f64, Met)>,
    entries: Vec<Entry>,
    built: bool,
    finals: bool,
    ran: Instant,
    over: bool,
}

impl Default for Judge {
    fn default() -> Self {
        Judge { began: None, asked: Vec::new(), entries: Vec::new(), built: false, finals: false, ran: Instant::now(), over: false }
    }
}

/// The building thread is told to stop.
static STOP: AtomicBool = AtomicBool::new(false);

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_unstable_by(f64::total_cmp);
    match v.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

impl Entry {
    /// `of` a way over the same of the usual one: 0.9 is a tenth quicker.
    fn against(&self, i: usize, of: impl Fn(&Way) -> &Vec<f64>) -> f64 {
        median(of(&self.ways[i])) / median(of(&self.ways[0]))
    }

    fn best(&self) -> Option<usize> {
        (1..self.ways.len())
            .filter(|&i| !self.ways[i].out && self.ways[i].heats.len() >= HEATS)
            .min_by(|&a, &b| self.against(a, |w| &w.heats).total_cmp(&self.against(b, |w| &w.heats)))
            .filter(|&i| self.against(i, |w| &w.heats) < WORTH)
    }

    /// The way whose turn it is.
    fn next(&self, finals: bool) -> Option<usize> {
        if self.ways.is_empty() || self.ways[0].out {
            return None;
        }
        if !finals {
            return (0..self.ways.len()).filter(|&i| !self.ways[i].out && self.ways[i].heats.len() < HEATS).min_by_key(|&i| self.ways[i].heats.len());
        }
        let best = self.best().filter(|&i| !self.ways[i].out)?;
        [best, 0].into_iter().filter(|&i| self.ways[i].finals.len() < FINALS).min_by_key(|&i| self.ways[i].finals.len())
    }
}

impl Judge {
    pub(crate) fn looking(&mut self) -> bool {
        self.asked.is_empty() && self.began.get_or_insert_with(Instant::now).elapsed() < LOOK
    }

    /// The look is over: what each program costs, by its key.
    pub(crate) fn build(&mut self, mut programs: Vec<(usize, String, f64, Met)>) -> bool {
        if !self.asked.is_empty() || self.over {
            return false;
        }
        programs.sort_by(|a, b| b.2.total_cmp(&a.2));
        let all: f64 = programs.iter().map(|p| p.2).sum();
        let seen = programs.len();
        programs.truncate(HEAVY);
        if programs.is_empty() {
            self.over = true;
            tracing::warn!("judge: no compute program could be compared with itself");
            return false;
        }
        tracing::info!(
            programs = seen, ms_a_frame = format_args!("{all:.2}"), raced = programs.len(),
            raced_ms = format_args!("{:.2}", programs.iter().map(|p| p.2).sum::<f64>()), "judge: the dearest programs are written in other ways now"
        );
        self.asked = programs.clone();
        self.ran = Instant::now();
        std::thread::Builder::new()
            .name("moonshine-judge".into())
            .spawn(move || {
                crate::host::background_thread(false);
                for (program, hash, cost, met) in programs {
                    if STOP.load(Relaxed) {
                        return;
                    }
                    let ways = ways(&met);
                    if ways.len() > 1 {
                        crate::trial::judging(|j| j.entries.push(Entry { program, hash, cost, ways }));
                    }
                }
                crate::trial::judging(|j| j.built = true);
            })
            .is_ok()
    }

    /// The pipeline to run ahead of the title's for `program` now, and which way it is.
    pub(crate) fn pick(&mut self, program: usize) -> Option<(usize, ID3D12PipelineState)> {
        if self.over {
            return None;
        }
        let entry = self.entries.iter().find(|e| e.program == program)?;
        let way = entry.next(self.finals)?;
        self.ran = Instant::now();
        Some((way, entry.ways[way].pso.clone()))
    }

    /// `way` of `program` took `ours` microseconds where the title's took `title`; `same`: the results are.
    pub(crate) fn ran(&mut self, program: usize, way: usize, ours: f64, title: f64, same: bool) {
        let finals = self.finals;
        let Some(entry) = self.entries.iter_mut().find(|e| e.program == program) else { return };
        let Some(w) = entry.ways.get_mut(way) else { return };
        if !same {
            w.out = true;
        } else if title > 0.0 {
            if finals { &mut w.finals } else { &mut w.heats }.push(ours / title);
        }
    }

    /// Once a frame.
    pub(crate) fn frame(&mut self) {
        if self.over || self.asked.is_empty() {
            return;
        }
        let left = self.entries.iter().any(|e| e.next(self.finals).is_some());
        if !self.built || (left && self.ran.elapsed() < QUIET) {
            return;
        }
        if !self.finals {
            self.heats_said();
            self.finals = true;
            self.ran = Instant::now();
        } else {
            self.finals_said();
            self.over = true;
            STOP.store(true, Relaxed);
        }
    }

    /// What each way alone would give everywhere: nothing is picked here, so luck has no say.
    fn heats_said(&self) {
        for &(name, tricks) in tricks::RACED {
            let (mut n, mut out, mut quicker, mut was, mut saved) = (0, 0, 0, 0.0, 0.0);
            for e in &self.entries {
                let Some(i) = e.ways.iter().position(|w| w.tricks == tricks) else { continue };
                if e.ways[i].out || e.ways[0].out {
                    out += 1;
                    continue;
                }
                let ratio = e.against(i, |w| &w.heats);
                if ratio.is_finite() {
                    n += 1;
                    quicker += u32::from(ratio < WORTH);
                    was += e.cost;
                    saved += e.cost * (1.0 - ratio);
                }
            }
            tracing::info!(
                way = name, programs = n, quicker, other_results = out, of_ms = format_args!("{was:.2}"),
                saved_ms = format_args!("{saved:.3}"), "judge: one way for every program it can write"
            );
        }
        for e in self.entries.iter().take(HEAVY) {
            let ways: Vec<String> = (1..e.ways.len())
                .map(|i| {
                    let w = &e.ways[i];
                    let name = tricks::name(w.tricks);
                    if w.out { format!("{name} out") } else { format!("{name} {:+.1}%", (e.against(i, |w| &w.heats) - 1.0) * 100.0) }
                })
                .collect();
            tracing::info!(hash = e.hash, cost_ms = format_args!("{:.3}", e.cost), ways = ways.join(", "), "judge: a program's race (minus: quicker)");
        }
    }

    fn finals_said(&self) {
        let (mut held, mut lost, mut saved) = (0, 0, 0.0);
        for e in &self.entries {
            let Some(i) = e.best() else { continue };
            if e.ways[i].out || e.ways[i].finals.len() < FINALS / 2 || e.ways[0].finals.len() < FINALS / 2 {
                lost += 1;
                continue;
            }
            let (first, again) = (e.against(i, |w| &w.heats), e.against(i, |w| &w.finals));
            // (All counted, those too that turned out slower: leaving them out would let luck in again.)
            saved += e.cost * (1.0 - again);
            held += u32::from(again < WORTH);
            tracing::info!(
                hash = e.hash, way = tricks::name(e.ways[i].tricks), cost_ms = format_args!("{:.3}", e.cost),
                first = format_args!("{:+.1}%", (first - 1.0) * 100.0), again = format_args!("{:+.1}%", (again - 1.0) * 100.0),
                "judge: a final (minus: quicker)"
            );
        }
        tracing::info!(
            raced = self.entries.len(), held, not_judged = lost, saved_ms_a_frame = format_args!("{saved:.3}"),
            "judge: done; what the winners save, by runs they were not picked by"
        );
    }
}

/// A program in every way that differs, the usual one first.
fn ways(met: &Met) -> Vec<Way> {
    let Some(host) = crate::host::host() else { return Vec::new() };
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut out = Vec::new();
    for tricks in std::iter::once(0).chain(tricks::RACED.iter().map(|r| r.1)) {
        let made = met.shader.written_with(tricks);
        let Ok(made) = made else { continue };
        if binds(&made) != met.binds {
            if tricks == 0 {
                // Not the form the title runs.
                return Vec::new();
            }
            continue;
        }
        if seen.contains(&made.dxil) {
            continue;
        }
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(met.root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: made.dxil.as_ptr().cast(), BytecodeLength: made.dxil.len() },
            ..Default::default()
        };
        // SAFETY: the signature and the code live through the call.
        let pso = unsafe { host.device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) };
        drop(std::mem::ManuallyDrop::into_inner(desc.pRootSignature));
        match pso {
            Ok(pso) => out.push(Way { tricks, pso, heats: Vec::new(), finals: Vec::new(), out: false }),
            Err(e) if tricks == 0 => {
                tracing::warn!(%e, "judge: the usual way was refused");
                return Vec::new();
            }
            Err(e) => tracing::info!(way = tricks::name(tricks), %e, "judge: a way was refused"),
        }
        seen.push(made.dxil);
    }
    out
}

/// A program written with `tricks`, for [`Shader::written_with`].
pub(crate) fn write(container: &[u8], tricks: u32) -> Result<HostShader, String> {
    tricks::with(tricks, || emit::translate(container)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_run_counts() {
        assert_eq!(median(&[3.0, 1.0, 9.0]), 3.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 9.0]), 3.0);
        assert!(median(&[]).is_nan());
    }
}
