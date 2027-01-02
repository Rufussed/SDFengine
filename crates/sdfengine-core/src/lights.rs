//! The lights of a level: suns, point lights and spot lights, as Blender exports them to a GLB file with the
//! extension `KHR_lights_punctual`. Which of them the renderer can use is up to that.

use glam::{Mat4, Vec3};
use serde_json::Value;

/// Blender's exporter turns watts into lumens at this rate, which this undoes.
const LUMENS_PER_WATT: f32 = 683.0;
/// How many lamps throw shadows if they don't say so themselves. Each takes another look at the whole scene, and a
/// point light takes six.
const SHADOWS: usize = 4;
/// A lamp without a range of its own reaches as far as it gives a surface this much light, in watts per square
/// metre. A usual sun gives about 2.7.
const FAINT: f32 = 0.01;

/// What shape the light has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    /// Shines everywhere in the same direction.
    Sun,
    /// Shines in all directions.
    Point,
    /// Shines in a cone. These are the angles between its middle and where the light starts to fade, and where it
    /// ends, in radians.
    Spot { inner: f32, outer: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub kind: LightKind,
    /// Linear red, green and blue. Warm lamps can have parts above 1.
    pub color: Vec3,
    /// The strength as in Blender: watts per square metre for a sun, and watts for the others.
    pub strength: f32,
    pub position: Vec3,
    /// The direction in which it shines. Means nothing for a point light.
    pub ahead: Vec3,
    /// How far it reaches, in metres. Means nothing for a sun.
    pub range: f32,
    pub shadows: bool,
    /// What the custom property `shadows` says.
    asked_shadows: Option<bool>,
}

impl Light {
    /// Reads the light of a node, whose place is `matrix`.
    pub fn read(light: &gltf::khr_lights_punctual::Light, matrix: Mat4) -> Self {
        use gltf::khr_lights_punctual::Kind;
        let kind = match light.kind() {
            Kind::Directional => LightKind::Sun,
            Kind::Point => LightKind::Point,
            Kind::Spot {
                inner_cone_angle,
                outer_cone_angle,
            } => LightKind::Spot {
                inner: inner_cone_angle,
                outer: outer_cone_angle,
            },
        };
        let color = Vec3::from(light.color());
        let watts = light.intensity() / LUMENS_PER_WATT;
        // Lamps are measured by how much they send in one direction, not in all of them.
        let strength = match kind {
            LightKind::Sun => watts,
            _ => watts * 4.0 * std::f32::consts::PI,
        };
        let far = (watts * color.max_element() / FAINT).max(0.0).sqrt();
        Self {
            kind,
            color,
            strength,
            position: matrix.w_axis.truncate(),
            // Like cameras, they look along their own -z.
            ahead: matrix
                .transform_vector3(Vec3::NEG_Z)
                .normalize_or(Vec3::NEG_Y),
            range: light.range().unwrap_or(far).max(0.1),
            shadows: kind == LightKind::Sun,
            asked_shadows: None,
        }
    }

    /// Reads the custom properties of its node.
    pub fn read_properties(&mut self, extras: &gltf::json::Extras) -> Result<(), String> {
        self.asked_shadows = read_shadows(extras)?;
        Ok(())
    }
}

/// The custom property `shadows`, which Blender stores as a checkbox or a number.
fn read_shadows(extras: &gltf::json::Extras) -> Result<Option<bool>, String> {
    let Some(raw) = extras else {
        return Ok(None);
    };
    let all: Value = serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
    let Some(value) = all.get("shadows") else {
        return Ok(None);
    };
    let on = value.as_bool().or(value.as_f64().map(|n| n != 0.0));
    on.map(Some)
        .ok_or("needs shadows to be on or off".to_owned())
}

/// Decides which lights throw shadows: those that ask for it, and the strongest of the others while there are few.
pub fn share_shadows(lights: &mut [Light]) {
    let mut left = SHADOWS;
    for light in lights.iter_mut() {
        light.shadows = light.asked_shadows.unwrap_or(light.kind == LightKind::Sun);
        if light.shadows && light.kind != LightKind::Sun {
            left = left.saturating_sub(1);
        }
    }
    let mut unsure: Vec<&mut Light> = lights
        .iter_mut()
        .filter(|light| light.kind != LightKind::Sun && light.asked_shadows.is_none())
        .collect();
    unsure.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    for light in unsure.into_iter().take(left) {
        light.shadows = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;

    /// Made by tools/make_lights_test.py, with Blender's own exporter.
    const LIGHTS: &[u8] = include_bytes!("../tests/data/lights.glb");

    #[test]
    fn lights_come_out_as_they_were_in_blender() {
        let level = Level::from_glb(LIGHTS).unwrap();
        assert_eq!(
            level.problems,
            ["Second sun is another sun, but a scene can have only one"]
        );
        let sun = level.sun.unwrap();
        assert!((sun.strength - 2.7).abs() < 1e-3, "{}", sun.strength);
        assert!(sun.color.abs_diff_eq(Vec3::new(1.0, 0.3, 0.4), 1e-3));
        // It was turned by 80 degrees around Blender's x axis, so it is low and shines along Blender's +y.
        let ahead = Vec3::new(
            0.0,
            -crate::maths::sin(10f32.to_radians()),
            -crate::maths::cos(10f32.to_radians()),
        );
        assert!(sun.ahead.abs_diff_eq(ahead, 1e-3), "{}", sun.ahead);
        assert!(sun.shadows);

        assert_eq!(level.lights.len(), 2);
        let of =
            |kind: fn(&LightKind) -> bool| level.lights.iter().find(|l| kind(&l.kind)).unwrap();
        let point = of(|kind| *kind == LightKind::Point);
        assert!((point.strength - 1000.0).abs() < 0.1, "{}", point.strength);
        assert!(point.position.abs_diff_eq(Vec3::new(1.0, 3.0, -2.0), 1e-4));
        assert_eq!((point.range, point.shadows), (7.0, false));
        let spot = of(|kind| matches!(kind, LightKind::Spot { .. }));
        assert!((spot.strength - 500.0).abs() < 0.1, "{}", spot.strength);
        assert!(spot.ahead.abs_diff_eq(Vec3::NEG_Y, 1e-4));
        assert!(spot.shadows && spot.range > 20.0 && spot.range < 200.0);
        assert!(matches!(spot.kind, LightKind::Spot { outer, .. } if (outer - 0.5).abs() < 1e-4));
    }

    #[test]
    fn only_a_few_lamps_throw_shadows() {
        let lamp = |strength: f32, asked_shadows| Light {
            kind: LightKind::Point,
            color: Vec3::ONE,
            strength,
            position: Vec3::ZERO,
            ahead: Vec3::NEG_Y,
            range: 10.0,
            shadows: false,
            asked_shadows,
        };
        let mut lamps: Vec<Light> = (0..8).map(|n| lamp(n as f32, None)).collect();
        lamps.push(lamp(0.1, Some(true)));
        lamps.push(lamp(100.0, Some(false)));
        share_shadows(&mut lamps);
        let with: Vec<f32> = lamps
            .iter()
            .filter(|l| l.shadows)
            .map(|l| l.strength)
            .collect();
        assert_eq!(with, [5.0, 6.0, 7.0, 0.1]);
    }
}
