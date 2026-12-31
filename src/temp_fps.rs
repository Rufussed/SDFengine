use bevy::prelude::*;
pub fn fps(mut n: Local<(u32, f32)>, time: Res<Time<Real>>) {
    n.0 += 1; n.1 += time.delta_secs();
    if n.1 > 4.0 { println!("MS {:.1}", n.1 / n.0 as f32 * 1000.0); *n = (0, 0.0); }
}
