//! With `MLN_BENCH_SPANS` set, a record of the shader and pipeline work of a
//! scenario's process: the time of each span the libraries open around
//! compiling a shader or making a pipeline, and how much of each frame that
//! work took. `exec` prints it to stderr when the scenario ends.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Metadata, Subscriber};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

/// The spans whose time a frame spends on shaders and pipelines: the
/// engine's misses of its caches, and Metal's reflection pipeline, which a
/// shader's first bindings make. Spans inside one of these count in it.
const COMPILES: [&str; 3] = ["create_shader", "create_pipeline", "mtl_reflect"];

/// Whether `MLN_BENCH_SPANS` asks for the record.
pub(crate) fn enabled() -> bool {
    std::env::var_os("MLN_BENCH_SPANS").is_some_and(|value| !value.is_empty() && value != "0")
}

#[derive(Default)]
struct Stat {
    count: u64,
    cached: u64,
    total: Duration,
    max: Duration,
}

struct Frame {
    time: Duration,
    compile: Duration,
    compiles: u32,
}

#[derive(Default)]
struct State {
    spans: BTreeMap<&'static str, Stat>,
    frames: Vec<Frame>,
    /// Compile time outside any frame span.
    outside: Duration,
}

static STATE: Mutex<State> = Mutex::new(State { spans: BTreeMap::new(), frames: Vec::new(), outside: Duration::ZERO });

struct Start(Instant);
struct Cached;
#[derive(Default)]
struct FrameCompiles {
    time: Duration,
    count: u32,
}

/// Records whether a span's `cached` field is true.
struct CachedVisitor(bool);

impl Visit for CachedVisitor {
    fn record_bool(&mut self, field: &Field, value: bool) {
        if field.name() == "cached" {
            self.0 |= value;
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

/// The layer that keeps the record.
pub(crate) struct SpanLayer;

impl SpanLayer {
    /// Whether the layer reads spans of `metadata`: the libraries'.
    pub(crate) fn reads(metadata: &Metadata<'_>) -> bool {
        metadata.is_span() && metadata.target().starts_with("mln_")
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for SpanLayer {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut extensions = span.extensions_mut();
        extensions.insert(Start(Instant::now()));
        let mut visitor = CachedVisitor(false);
        attrs.record(&mut visitor);
        if visitor.0 {
            extensions.insert(Cached);
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut visitor = CachedVisitor(false);
        values.record(&mut visitor);
        if visitor.0 {
            span.extensions_mut().replace(Cached);
        }
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else { return };
        let name = span.metadata().name();
        let (elapsed, cached, frame) = {
            let mut extensions = span.extensions_mut();
            let Some(Start(start)) = extensions.get_mut::<Start>() else { return };
            (start.elapsed(), extensions.get_mut::<Cached>().is_some(), extensions.remove::<FrameCompiles>())
        };
        let mut state = STATE.lock();
        let stat = state.spans.entry(name).or_default();
        stat.count += 1;
        stat.cached += u64::from(cached);
        stat.total += elapsed;
        stat.max = stat.max.max(elapsed);
        if name == "frame" {
            let frame = frame.unwrap_or_default();
            state.frames.push(Frame { time: elapsed, compile: frame.time, compiles: frame.count });
            return;
        }
        if !COMPILES.contains(&name) {
            return;
        }
        let nested = span.scope().skip(1).any(|ancestor| COMPILES.contains(&ancestor.metadata().name()));
        if nested {
            return;
        }
        match span.scope().skip(1).find(|ancestor| ancestor.metadata().name() == "frame") {
            Some(frame) => {
                drop(state);
                let mut extensions = frame.extensions_mut();
                if extensions.get_mut::<FrameCompiles>().is_none() {
                    extensions.insert(FrameCompiles::default());
                }
                if let Some(compiles) = extensions.get_mut::<FrameCompiles>() {
                    compiles.time += elapsed;
                    compiles.count += 1;
                }
            }
            None => state.outside += elapsed,
        }
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e3
}

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    let index = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// The record, as text.
pub(crate) fn report(scenario: &str) -> String {
    let state = STATE.lock();
    let mut out = String::new();
    let _ = writeln!(out, "== spans of {scenario}");
    let _ = writeln!(
        out,
        "{:<24} {:>6} {:>7} {:>10} {:>9} {:>9}",
        "span", "count", "cached", "total ms", "mean ms", "max ms"
    );
    for (name, stat) in &state.spans {
        #[expect(clippy::cast_precision_loss)]
        let mean = if stat.count == 0 { 0.0 } else { ms(stat.total) / stat.count as f64 };
        let _ = writeln!(
            out,
            "{name:<24} {:>6} {:>7} {:>10.2} {:>9.3} {:>9.3}",
            stat.count,
            stat.cached,
            ms(stat.total),
            mean,
            ms(stat.max)
        );
    }
    let frames = &state.frames;
    let compiling: Vec<&Frame> = frames.iter().filter(|frame| frame.compiles > 0).collect();
    let inside: Duration = compiling.iter().map(|frame| frame.compile).sum();
    let _ = writeln!(
        out,
        "frames {}, of which {} compiled; compile ms in frames {:.2}, outside frames {:.2}",
        frames.len(),
        compiling.len(),
        ms(inside),
        ms(state.outside)
    );
    let mut all: Vec<Duration> = frames.iter().map(|frame| frame.time).collect();
    all.sort_unstable();
    let mut clean: Vec<Duration> = frames.iter().filter(|frame| frame.compiles == 0).map(|frame| frame.time).collect();
    clean.sort_unstable();
    let _ = writeln!(
        out,
        "frame ms: p50 {:.2} p99 {:.2} max {:.2}; frames without compiles: p50 {:.2} p99 {:.2} max {:.2}",
        ms(percentile(&all, 0.5)),
        ms(percentile(&all, 0.99)),
        ms(all.last().copied().unwrap_or_default()),
        ms(percentile(&clean, 0.5)),
        ms(percentile(&clean, 0.99)),
        ms(clean.last().copied().unwrap_or_default()),
    );
    let mut slowest: Vec<(usize, &Frame)> = frames.iter().enumerate().collect();
    slowest.sort_by_key(|(_, frame)| std::cmp::Reverse(frame.time));
    let _ = writeln!(out, "slowest frames (index: frame ms, compile ms, compiles):");
    for (index, frame) in slowest.iter().take(10) {
        let _ = writeln!(out, "  {index:>5}: {:>8.2} {:>8.2} {:>4}", ms(frame.time), ms(frame.compile), frame.compiles);
    }
    out
}
