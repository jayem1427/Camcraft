//! The simulation speed probe: how long a real project takes to open and to
//! give its first frames, how long the stock removal takes before playback,
//! and what one playback frame costs, by named piece. A tool for a person,
//! not a gate: it runs only on a file that `CAMCRAFT_SIM_PROBE` names.
//! Provenance: our own frame-cost spans over our own shell.
//!
//! `CAMCRAFT_SIM_PROBE=job.camproj cargo test --release -p camcraft-ui --lib
//! sim_speed_probe -- --ignored --nocapture`

use std::time::{Duration, Instant};

use super::*;
use crate::egui_app::shell::VIEW3D_FORMAT;
use crate::frame_cost;

const FRAMES: u32 = 60;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn show(costs: Vec<frame_cost::Cost>, over: u32, least: f64) {
    let mut costs = costs;
    costs.sort_by_key(|c| std::cmp::Reverse(c.total));
    for c in costs.iter().filter(|c| ms(c.total) / f64::from(over) >= least) {
        println!("   {:<44} {:>10.3} ms {:>6.1}x", c.name, ms(c.total) / f64::from(over), f64::from(c.count) / f64::from(over));
    }
}

#[test]
#[ignore = "heavy lane (a measurement on a file that the caller names, nothing is asserted): CAMCRAFT_SIM_PROBE=job.camproj, release"]
fn sim_speed_probe() {
    let Ok(path) = std::env::var("CAMCRAFT_SIM_PROBE") else { return };
    let gpu = crate::headless_gpu::test_gpu("sim_speed_probe").expect("adapter");
    let mut view = gpu.as_ref().map(|g| crate::viewport::View3D::new(&g.device, VIEW3D_FORMAT, 64, 48));
    let mut gate = crate::egui_app::scene_gate::SceneGate::default();
    let mut shell = ShellUi::blank();
    shell.state.gen_jobs.background = true;
    shell.state.post_jobs.background = true;
    let t0 = Instant::now();
    let (opened, costs) = frame_cost::record(|| shell.state.open_project_path(path.into()));
    println!("== open: {:.0} ms, {opened}: {}", ms(t0.elapsed()), shell.state.status);
    show(costs, 1, 20.0);
    let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).with_step_dt(1.0 / 60.0).build_ui_state(frame, shell);

    let mut step = |h: &mut Harness<'static, ShellUi>| -> [Duration; 3] {
        let t = Instant::now();
        let scene = world::collect(&h.state().state);
        let t1 = Instant::now();
        if let (Some(g), Some(v)) = (&gpu, view.as_mut()) {
            frame_cost::time("sync_scene", || crate::egui_app::view_pass::sync_scene(v, &g.device, &g.queue, &scene, &mut gate));
            g.queue.submit([]);
        }
        let t2 = Instant::now();
        h.step();
        frame_cost::time("field_view", || crate::actions::ensure_field_view(&mut h.state_mut().state));
        [t1 - t, t2 - t1, t2.elapsed()]
    };
    for n in 0..6 {
        let t = Instant::now();
        let (p, costs) = frame_cost::record(|| step(&mut h));
        println!("== frame {n}: {:.0} ms (scene {:.0}, upload {:.0}, ui {:.0})", ms(t.elapsed()), ms(p[0]), ms(p[1]), ms(p[2]));
        show(costs, 1, 100.0);
    }

    let (t, mut worst, mut last) = (Instant::now(), Duration::ZERO, Duration::ZERO);
    while h.state().state.program_waits() && t.elapsed() < Duration::from_secs(300) {
        let f = Instant::now();
        step(&mut h);
        worst = worst.max(f.elapsed());
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("== program check in the background: {:.1} s more, worst frame meanwhile {:.0} ms", t.elapsed().as_secs_f64(), ms(worst));
    for _ in 0..3 {
        let t = Instant::now();
        let (_, costs) = frame_cost::record(|| step(&mut h));
        last = last.max(t.elapsed());
        show(costs, 1, 100.0);
    }
    println!("== worst of the 3 frames that take its answer: {:.0} ms", ms(last));

    if std::env::var_os("CAMCRAFT_SIM_PROBE_OPEN_ONLY").is_some() {
        return;
    }
    h.state_mut().state.sim = Some(crate::state::Sim { t: 0.0, playing: true, speed: 1.0 });
    let t = Instant::now();
    let (mut first, mut worst, mut n, mut waits) = (None, Duration::ZERO, 0u32, 0u32);
    loop {
        let f = Instant::now();
        let ((), costs) = frame_cost::record(|| {
            step(&mut h);
        });
        if f.elapsed() > Duration::from_millis(250) {
            println!("== a slow frame: {:.0} ms", ms(f.elapsed()));
            show(costs, 1, 100.0);
        }
        worst = worst.max(f.elapsed());
        n += 1;
        let st = &h.state().state;
        waits += u32::from(crate::play_precalc::holds_playhead(st));
        let play = st.field_play.as_ref();
        if first.is_none() && play.and_then(camcraft_app::stock_play_worker::PlayWorker::shown_at).is_some_and(|k| k > 0) {
            first = Some(t.elapsed());
        }
        let done = play.is_some_and(|p| !matches!(p.precalc(), camcraft_app::stock_play::Precalc::Running { .. }));
        if done || t.elapsed() > Duration::from_secs(1200) {
            break;
        }
    }
    let secs = t.elapsed().as_secs_f64();
    println!(
        "== playing at once: first cut picture after {:.1} s; the calculation took {secs:.1} s, meanwhile {:.0} ms a frame, worst {:.0} ms, {waits} of {n} frames held, {} pictures, program at {:.1} s; {}",
        first.map_or(-1.0, |d| d.as_secs_f64()), 1000.0 * secs / f64::from(n), ms(worst),
        h.state().state.field_play.as_ref().map_or(0, |p| p.published()), h.state().state.sim.as_ref().map_or(0.0, |s| s.t), h.state().state.status
    );

    let sc = crate::egui_app::shell::cached_script(&mut h.state_mut().state);
    println!("== program: {} moves, {:.0} s", sc.segs.len(), sc.total);
    for part in 0..4u32 {
        let from = sc.total * (0.05 + 0.25 * f64::from(part));
        h.state_mut().state.sim = Some(crate::state::Sim { t: from, playing: true, speed: 1.0 });
        (0..3).for_each(|_| {
            step(&mut h);
        });
        let (mut sum, mut max) = ([Duration::ZERO; 3], Duration::ZERO);
        let views = h.state().state.field_play.as_ref().map_or(0, |p| p.published());
        let t = Instant::now();
        let ((), costs) = frame_cost::record(|| {
            for _ in 0..FRAMES {
                let f = Instant::now();
                let p = step(&mut h);
                max = max.max(f.elapsed());
                (0..3).for_each(|i| sum[i] += p[i]);
            }
        });
        let views = h.state().state.field_play.as_ref().map_or(0, |p| p.published()) - views;
        let each = sum.map(|d| ms(d) / f64::from(FRAMES));
        println!(
            "== play from {from:.0} s: {:.1} ms a frame (scene {:.1}, upload {:.1}, ui {:.1}), worst {:.0} ms, {views} stock pictures in {:.1} s",
            each.iter().sum::<f64>(), each[0], each[1], each[2], ms(max), t.elapsed().as_secs_f64()
        );
        show(costs, FRAMES, 0.3);
    }
}
