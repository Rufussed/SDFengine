// TEMP: SHOTS="name:sec:x,y,z:yaw:pitch;..."
use bevy::{prelude::*, render::view::screenshot::{Screenshot, save_to_disk}};
use crate::{camera::Pov, settings::Settings};
pub fn shots(mut frame: Local<u32>, mut pov: Single<&mut Pov>, mut settings: ResMut<Settings>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    const N: u32 = 30;
    let Ok(all) = std::env::var("SHOTS") else { return };
    let warm: u32 = std::env::var("WARM").ok().and_then(|w| w.parse().ok()).unwrap_or(30);
    let all: Vec<_> = all.split(';').collect();
    let f = *frame; *frame += 1;
    let n = (f.max(warm) - warm) / N;
    if n as usize >= all.len() { exit.write(AppExit::Success); return; }
    let p: Vec<_> = all[n as usize].split(':').collect();
    let num = |s: &str| s.parse::<f32>().unwrap();
    settings.sky.speed = 0.0; settings.sky.ahead = num(p[1]) / 60.0;
    let v: Vec<f32> = p[2].split(',').map(num).collect();
    let (yaw, pitch) = (num(p[3]).to_radians(), num(p[4]).to_radians());
    **pov = Pov::looking(Vec3::new(v[0], v[1], v[2]), Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()));
    if f >= warm && (f - warm) % N == N - 5 {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("/tmp/s/{}.png", p[0])));
    }
}
