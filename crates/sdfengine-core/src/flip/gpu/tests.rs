//! Compares the graphics chip with the processor, on whatever graphics driver there is. Without any,
//! these do nothing, except on GitHub, which has to have one.

use crate::{
    flip::{Chip, DT, Flip, PER_CELL, RATE},
    maths,
    physics::World,
    structure::tests::{from_glb, run, shoot},
};
use glam::Vec3;
use std::{
    pin::pin,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

/// Waits for something that is never far away.
fn wait<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(value) = future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            return value;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The way to the graphics driver. All tests share it and it is never closed, because the Vulkan library
/// now and then crashes when one test opens or closes it while another one uses it.
static INSTANCE: LazyLock<wgpu::Instance> =
    LazyLock::new(|| wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()));

fn chip() -> Option<Chip> {
    // One at a time, for the same reason.
    static OPENING: Mutex<()> = Mutex::new(());
    let _opening = OPENING.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(adapter) = wait(INSTANCE.request_adapter(&Default::default())) else {
        assert!(std::env::var_os("GITHUB_ACTIONS").is_none());
        println!("Not tested, as there is no graphics driver");
        return None;
    };
    println!("On {}", adapter.get_info().name);
    let (device, queue) = wait(adapter.request_device(&Default::default())).unwrap();
    // Anything wrong while the water runs fails the test.
    device.on_uncaptured_error(Arc::new(|error| panic!("{error}")));
    Some(Chip::new(device, queue))
}

/// Runs both for some seconds, as a game does.
fn flow(world: &mut World, flip: &mut Flip, seconds: f32) {
    for _ in 0..(seconds * RATE) as usize {
        run(world, DT);
        let changed = std::mem::take(&mut world.changed);
        let start = Instant::now();
        while flip.is_gpu_busy().unwrap() {
            assert!(start.elapsed() < Duration::from_secs(20), "it got stuck");
            std::thread::sleep(Duration::from_millis(1));
        }
        flip.step_on_gpu(world, &changed);
    }
}

/// Average depth of the water between two walls of the basin with chambers, in metres, from the cells.
fn depth(flip: &Flip, left: f32, right: f32) -> f32 {
    let mut sum = 0.0;
    for (i, density) in flip.density.iter().enumerate() {
        let x = flip.origin.x + (flip.walls.place(i).x as f32 + 0.5) * flip.cell;
        if (left..right).contains(&x) {
            sum += density * flip.walls.room(i).max(0.2);
        }
    }
    sum * maths::powi(flip.cell, 3) / ((right - left) * 16.0)
}

fn scene(chip: &Chip) -> (World, Flip) {
    let (world, level) = from_glb(include_bytes!("../../../tests/data/water-chambers.glb"));
    let mut flip = Flip::new(&level.water, &world, 1.0).unwrap();
    flip.move_to_gpu(chip);
    (world, flip)
}

#[test]
fn still_water_stays_and_falls_asleep() {
    let Some(chip) = chip() else { return };
    let (mut world, mut flip) = scene(&chip);
    let count = flip.positions.len();
    let full = count as f32 / PER_CELL / (16.0 * 16.0);
    flow(&mut world, &mut flip, 4.0);
    let left = depth(&flip, -22.0, -6.0);
    println!("{left:.2} m of {full:.2}, asleep {}", flip.is_asleep());
    assert_eq!(flip.count(), count);
    assert!((left - full).abs() < 0.5);
    assert!(flip.is_asleep());
}

/// The same shot on the graphics chip and on the processor.
#[test]
fn chambers_level_out_as_on_the_processor() {
    let Some(chip) = chip() else { return };
    let down = Vec3::new(1.0, -1.0, 0.0).normalize();
    let from = Vec3::new(-15.0, 14.0, 0.0);
    let (mut world, mut flip) = scene(&chip);
    let (mut same_world, level) =
        from_glb(include_bytes!("../../../tests/data/water-chambers.glb"));
    let mut same = Flip::new(&level.water, &same_world, 1.0).unwrap();
    shoot(&mut world, from, down);
    shoot(&mut same_world, from, down);
    for second in [2, 4, 6, 8, 10] {
        flow(&mut world, &mut flip, 2.0);
        crate::flip::tests::flow(&mut same_world, &mut same, 2.0);
        let levels = |flip: &Flip| [depth(flip, -22.0, -6.0), depth(flip, -4.0, 8.0)];
        let (here, there) = (levels(&flip), levels(&same));
        println!("{second:2} s: {here:.2?} m, and {there:.2?} on the processor");
        for (a, b) in here.iter().zip(there) {
            assert!((a - b).abs() < 1.0, "{a} {b}");
        }
    }
    assert!(flip.count() as f32 > same.count() as f32 * 0.97);
}

#[test]
fn new_water_can_start_while_the_old_is_on_its_way() {
    let Some(chip) = chip() else { return };
    for _ in 0..3 {
        let (mut world, mut flip) = scene(&chip);
        shoot(&mut world, Vec3::new(-15.0, 14.0, 0.0), Vec3::NEG_Y);
        flow(&mut world, &mut flip, 0.2);
    }
}

/// A spring on a block above a remover, on the graphics chip and on the processor.
#[test]
fn sources_and_removers_work_as_on_the_processor() {
    let Some(chip) = chip() else { return };
    for direction in [Some(Vec3::X), None] {
        let (mut world, mut flip) = crate::flip::tests::spring(6000.0, direction, 2.0);
        let (mut same_world, mut same) = crate::flip::tests::spring(6000.0, direction, 2.0);
        flip.move_to_gpu(&chip);
        for second in 1..=4 {
            flow(&mut world, &mut flip, 1.0);
            crate::flip::tests::flow(&mut same_world, &mut same, 1.0);
            let (here, there) = (flip.count(), same.count());
            println!("{second} s: {here} particles, and {there} on the processor");
            // It is a few steps behind.
            assert!(here.abs_diff(there) < there / 4, "{here} {there}");
        }
    }
}

/// Water that falls into a pool that has gone to sleep. A pool like that has no sources.
#[test]
fn water_can_be_added_to_a_sleeping_pool() {
    let Some(chip) = chip() else { return };
    let (mut world, mut flip) = scene(&chip);
    flow(&mut world, &mut flip, 8.0);
    assert!(flip.is_asleep());
    let before = flip.count();
    flip.add(Vec3::new(-14.0, 15.0, 0.0), Vec3::NEG_Y * 40.0, 10.0);
    assert!(!flip.is_asleep());
    flow(&mut world, &mut flip, 1.0);
    let added = flip.count() - before;
    assert!((76..=80).contains(&added), "{added}");
}
