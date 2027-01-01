//! A quick way to draw matte things of one colour, for the ground most of all: it fills more of the
//! screen than anything else. `ground.wesl` has the sums, which come to the same as Bevy's own material.

use bevy::{
    asset::embedded_asset,
    camera::{primitives::Aabb, visibility::VisibilitySystems},
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use sdfengine_core::{level::Visual, surface::Surface};

const SHADER: &str = "embedded://sdfengine_bevy/ground.wesl";
/// A platform that is at least this wide, in metres, is taken for the ground...
const GROUND_WIDTH: f32 = 24.0;
/// ...if it is this many times as wide as it is thick, so that it isn't a building.
const FLAT: f32 = 2.0;
/// Shadows are blurred at the edges, so they reach this much further than what throws them, in metres.
const BLUR: f32 = 8.0;
/// The box around everything that throws a shadow changes in steps of this many metres, so that it
/// isn't sent to the graphics chip all the time.
const STEP: f32 = 4.0;

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "ground.wesl");
        app.add_plugins(MaterialPlugin::<MatteMaterial>::default())
            .add_systems(
                PostUpdate,
                find_casters
                    .after(TransformSystems::Propagate)
                    .after(VisibilitySystems::CalculateBounds),
            );
    }
}

/// Marks the ground. There is one at most in a scene.
#[derive(Component)]
pub struct Ground;

#[derive(Clone, Copy, ShaderType)]
struct MatteUniform {
    /// Linear, with the roughness as the last part.
    color: Vec4,
    /// Two corners of a box around everything that throws a shadow on this.
    casters_low: Vec3,
    casters_high: Vec3,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct MatteMaterial {
    #[uniform(0)]
    uniform: MatteUniform,
}

impl MatteMaterial {
    /// The material for a surface, or `None` if there is more to that than this can draw.
    pub fn of(surface: &Surface) -> Option<Self> {
        let maps = surface.maps.all();
        let simple = maps.iter().all(Option::is_none)
            && surface.metallic == 0.0
            && surface.glow == Vec3::ZERO
            && surface.opacity >= 1.0
            && surface.cutout.is_none()
            && !surface.double_sided;
        simple.then(|| Self {
            uniform: MatteUniform {
                color: surface.color.extend(surface.roughness),
                // Anything could be in the way, until somebody knows better.
                casters_low: Vec3::splat(-1e6),
                casters_high: Vec3::splat(1e6),
            },
        })
    }
}

impl MatteMaterial {
    /// The same with another colour, which `change` makes of the one it has.
    pub fn recolored(&self, change: impl FnOnce(Vec3) -> Vec3) -> Self {
        let mut other = self.clone();
        let color = change(self.uniform.color.truncate());
        other.uniform.color = color.extend(self.uniform.color.w);
        other
    }
}

impl Material for MatteMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn enable_prepass() -> bool {
        // The camera has no prepass. Shadow maps are drawn either way.
        false
    }
}

/// Which of the things that are drawn as modelled is the ground: the widest platform, if it is wide enough. That
/// can't throw a shadow on its own sunny sides, so it doesn't count as something in the way there.
pub fn ground_among(visuals: &[Visual]) -> Option<usize> {
    let slabs = visuals.iter().enumerate();
    let slabs = slabs.filter_map(|(n, visual)| Some((n, visual.slab.as_ref()?)));
    let flat = slabs.filter(|(_, slab)| slab.width >= slab.thickness * FLAT);
    let wide = flat.map(|(n, slab)| (n, slab.width));
    let wide = wide.filter(|(_, width)| *width >= GROUND_WIDTH);
    wide.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n)
}

/// Whatever throws a shadow, except for the ground.
type Caster = (With<Mesh3d>, Without<Ground>, Without<NotShadowCaster>);

/// Tells the ground where shadows can come from.
fn find_casters(
    ground: Query<&MeshMaterial3d<MatteMaterial>, With<Ground>>,
    casters: Query<(&Aabb, &GlobalTransform), Caster>,
    mut materials: ResMut<Assets<MatteMaterial>>,
) {
    let Ok(ground) = ground.single() else {
        return;
    };
    let (low, high) = around(casters.iter().map(|(shape, place)| {
        let turn = place.affine().matrix3;
        let reach = turn.abs() * Vec3::from(shape.half_extents);
        (place.transform_point(shape.center.into()), reach)
    }));
    let known = materials.get(&ground.0).map(|material| material.uniform);
    if known.is_some_and(|known| (known.casters_low, known.casters_high) != (low, high))
        && let Some(mut material) = materials.get_mut(&ground.0)
    {
        material.uniform.casters_low = low;
        material.uniform.casters_high = high;
    }
}

/// Two corners of a box around other boxes, each given by its centre and how far it reaches from there.
fn around(boxes: impl Iterator<Item = (Vec3, Vec3)>) -> (Vec3, Vec3) {
    let (low, high) = boxes.fold((Vec3::MAX, Vec3::MIN), |(low, high), (centre, reach)| {
        (low.min(centre - reach), high.max(centre + reach))
    });
    if low.x > high.x {
        // There is nothing, so this is a box that nobody finds.
        return (Vec3::splat(-1e6), Vec3::splat(-1e6));
    }
    (
        ((low - BLUR) / STEP).floor() * STEP,
        ((high + BLUR) / STEP).ceil() * STEP,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadows_come_from_around_everything() {
        let boxes = [(Vec3::ZERO, Vec3::ONE), (Vec3::X * 20.0, Vec3::splat(2.0))];
        let (low, high) = around(boxes.into_iter());
        assert!(low.cmple(Vec3::splat(-1.0 - BLUR)).all());
        assert!(high.cmpge(Vec3::new(22.0, 2.0, 2.0) + BLUR).all());
        // It isn't much bigger than it has to be, either.
        assert!(
            (high - low)
                .cmple(Vec3::new(24.0, 4.0, 4.0) + 2.0 * (BLUR + STEP))
                .all()
        );
        // A small move changes nothing.
        let moved = boxes.map(|(centre, reach)| (centre + 0.01, reach));
        assert_eq!(around(moved.into_iter()), (low, high));
    }

    #[test]
    fn only_plain_surfaces_are_matte() {
        let plain = Surface {
            metallic: 0.0,
            ..default()
        };
        assert!(MatteMaterial::of(&plain).is_some());
        for other in [
            Surface {
                metallic: 1.0,
                ..plain
            },
            Surface {
                opacity: 0.5,
                ..plain
            },
            Surface {
                glow: Vec3::ONE,
                ..plain
            },
            Surface {
                double_sided: true,
                ..plain
            },
        ] {
            assert!(MatteMaterial::of(&other).is_none());
        }
    }
}
