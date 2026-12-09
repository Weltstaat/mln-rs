//! The shaders the renderer compiles ahead of the draws: those its layers
//! add from their values (`Layer::shaders`), which the backend starts
//! compiling on the renderer's pool (`Gpu::prepare_shader`).

use std::sync::{Arc, mpsc};

use mln_style::size::Size;
use mln_style::types::ProjectionDefinition;

use super::{TestRenderer, style_of, update_parameters};
use crate::camera::ConstrainMode;
use crate::camera::transform::Transform;
use crate::exec::pool::Pool;
use crate::map::MapMode;
use crate::tests::fake_gpu::ShaderCall;

const SIZE: Size = Size::new(64, 64);

const STYLE: &str = r#"{"version": 8, "sources": {}, "layers": [{"id": "background", "type": "background", "paint": {"background-color": "white"}}]}"#;

/// A transform of the tests' size, on the globe if `globe`.
fn transform(globe: bool) -> Transform {
    let mut transform = Transform::new(ConstrainMode::HeightOnly);
    transform.resize(SIZE).unwrap();
    if globe {
        transform.set_projection(ProjectionDefinition::from_name("vertical-perspective").into());
        assert!(transform.view().is_globe());
    }
    transform
}

/// The keys that `calls` made without preparing them first.
fn made_unprepared(calls: &[ShaderCall]) -> Vec<String> {
    let mut unprepared = Vec::new();
    for (at, call) in calls.iter().enumerate() {
        if let ShaderCall::Create(key) = call
            && !calls[..at].contains(&ShaderCall::Prepare(key.clone()))
        {
            unprepared.push(format!("{} {:?}", key.program().name, key.defines()));
        }
    }
    unprepared
}

/// The first frame's draws, and those of a frame in another projection,
/// make shaders the layers prepared before.
#[test]
fn draws_make_the_shaders_their_layers_prepared() {
    let style = Arc::new(style_of(STYLE));
    let mut renderer = TestRenderer::new(SIZE, &crate::tests::pool());
    for globe in [false, true] {
        let view = transform(globe).view().clone();
        renderer.frame(&Arc::new(update_parameters(Arc::clone(&style), view, MapMode::Continuous)));
        let calls = renderer.gpu.shader_calls();
        assert!(calls.iter().any(|call| matches!(call, ShaderCall::Create(_))), "globe {globe}: no draw");
        assert_eq!(made_unprepared(calls), Vec::<String>::new(), "globe {globe}");
    }
}

/// The compile jobs that the backend hands out run on the renderer's pool,
/// off the thread that draws.
#[test]
fn compile_jobs_run_on_the_renderers_pool() {
    let style = Arc::new(style_of(STYLE));
    let mut renderer = TestRenderer::new(SIZE, &crate::tests::pool());
    let (jobs, ran) = mpsc::channel();
    renderer.gpu.send_jobs_to(jobs);
    let view = transform(false).view().clone();
    renderer.frame(&Arc::new(update_parameters(style, view, MapMode::Continuous)));
    let (_, thread) = ran.recv().expect("a job ran");
    assert_ne!(thread, std::thread::current().id());
}

/// A compile job that hasn't started when its renderer goes doesn't run:
/// nothing draws with its shader anymore.
#[test]
fn compile_jobs_left_by_a_renderer_dont_run() {
    let pool = Pool::local();
    let style = Arc::new(style_of(STYLE));
    let (jobs, ran) = mpsc::channel();
    {
        let mut renderer = TestRenderer::new(SIZE, &pool);
        renderer.gpu.send_jobs_to(jobs);
        let view = transform(false).view().clone();
        renderer.frame(&Arc::new(update_parameters(style, view, MapMode::Continuous)));
    }
    pool.run_all();
    assert!(ran.try_recv().is_err(), "a job of a renderer that went ran");
}
