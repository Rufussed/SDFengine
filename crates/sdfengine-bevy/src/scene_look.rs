//! Turns a level into the world that it describes, and what that looks like.

use crate::{
    facades, ground,
    pieces::{
        IRON_ALPHA, NOISE_ALPHA, OwnLook, PLAIN_ALPHA, SAND_ALPHA, SNOW_ALPHA, STONE_ALPHA,
        SceneLook, WOOD_ALPHA,
    },
    render::{MirroredBox, MirroredGround},
    surfaces::{Pictures, Stack, SurfaceUniform},
};
use bevy::prelude::*;
use sdfengine_core::{
    chunks::Makeup,
    level::{BoxShape, Cut, Finish, Level},
    physics::World as Physics,
    substance::Substance,
    surface::Surface,
    surface_style::SurfaceStyle,
};

/// Builds what is in a level, except for its water, its lamps and what is drawn as it was modelled.
pub fn build_level(
    mut level: Level,
    pictures: &Pictures,
    images: &mut Assets<Image>,
) -> (Physics, SceneLook) {
    let mut look = SceneLook::default();
    let mut stack = Stack::new(pictures);
    let physics = Physics::from_level(&mut level);
    look.outward = facades::outward_sides(&physics, level.carvables.len());
    look.makeups = vec![None; level.carvables.len()];
    for body in &physics.bodies {
        if let Some(makeup) = look.makeups.get_mut(body.tower as usize) {
            *makeup = Some(Makeup {
                substance: body.piece.substance,
                style: body.piece.style.inside,
            });
        }
    }
    for carvable in level.carvables {
        look.tubes.push(if carvable.mesh.is_some() {
            Vec3::ZERO
        } else if carvable.finish == Finish::Stone {
            carvable.shape.size
        } else {
            tube(&carvable.shape, &level.cuts)
        });
        let surface = carvable.surface;
        let tint = if surface.is_own() {
            // Dust and mirrors only know this one colour.
            coded_color(stack.average(&surface), Finish::Plain)
        } else {
            coded_color(surface.color, surface.finish)
        };
        look.tints.push(carvable.visible.then_some(tint));
        // Glass is glass all the way through, unless something else is asked for.
        let glass_in_glass = |inside: &Surface| {
            [surface, *inside].map(|s| (s.finish, s.is_own())) == [(Finish::Glass, false); 2]
        };
        let inside = carvable.inside.filter(|inside| !glass_in_glass(inside));
        look.surfaces.push([
            stack.add(&surface),
            inside.map_or(SurfaceUniform::NONE, |inside| stack.add(&inside)),
        ]);
        look.insides.push(inside.map(|inside| {
            // Other things have no mirror on the inside.
            let finish = match inside.finish {
                Finish::Glass => Finish::Plain,
                other => other,
            };
            coded_color(inside.color, finish)
        }));
    }
    look.strings = level.strings.iter().map(|(_, surface)| *surface).collect();
    look.images = images.add(stack.image());
    let ground = ground::ground_among(&level.visuals);
    for (n, visual) in level.visuals.iter().enumerate() {
        if ground == Some(n)
            && let Some(slab) = &visual.slab
        {
            look.ground = MirroredGround::of(slab, stack.average(&visual.surface));
            continue;
        }
        let Some(shape) = visual.mirrored else {
            continue;
        };
        look.mirrored.push(MirroredBox {
            centre: shape.centre.extend(0.0),
            half_size: (shape.size * 0.5).extend(0.0),
            rotation: Vec4::from(shape.rotation),
            color: stack.average(&visual.surface).extend(0.0),
        });
    }
    (physics, look)
}

/// What something looks like all over that has this on the outside, and maybe something else inside. Without images, as
/// only those of a level are on the graphics chip.
pub fn own_look(surface: &Surface, inside: Option<&Surface>, substance: Substance) -> OwnLook {
    let pictures = Pictures::none();
    let mut stack = Stack::new(&pictures);
    let color = |surface: &Surface| {
        let finish = if surface.is_own() {
            Finish::Plain
        } else {
            surface.finish
        };
        coded_color(surface.color, finish)
    };
    OwnLook {
        tint: color(surface),
        inside: inside.map(color),
        surfaces: [
            stack.add(surface),
            inside.map_or(SurfaceUniform::NONE, |inside| stack.add(inside)),
        ],
        makeup: Some(Makeup {
            substance,
            style: SurfaceStyle::Smooth,
        }),
    }
}

/// The alpha says what else there is to draw than the colour. See [`SceneLook::tints`].
fn coded_color(color: Vec3, finish: Finish) -> Color {
    let alpha = match finish {
        Finish::Plain => PLAIN_ALPHA,
        Finish::Concrete => 0.0,
        Finish::Stone => STONE_ALPHA,
        Finish::Wood => WOOD_ALPHA,
        Finish::Iron => IRON_ALPHA,
        Finish::Noise => NOISE_ALPHA,
        Finish::Snow => SNOW_ALPHA,
        Finish::Sand => SAND_ALPHA,
        Finish::Glass => 1.0,
    };
    Color::linear_rgba(color.x, color.y, color.z, alpha)
}

/// Describes a round tower to the shader, with the hole down its middle if it has one.
fn tube(shape: &BoxShape, cuts: &[Cut]) -> Vec3 {
    if !shape.round {
        return Vec3::ZERO;
    }
    let radius = shape.size.x * 0.5;
    let round = cuts.iter().filter(|cut| cut.mesh.is_none());
    let inside = round.map(|cut| &cut.shape).find(|cut| {
        let apart = shape.rotation.inverse() * (cut.centre - shape.centre);
        cut.round && Vec2::new(apart.x, apart.z).length() < 0.1 && cut.size.x < shape.size.x
    });
    // Without a hole, nothing is as far down as this.
    inside.map_or(Vec3::new(radius, radius, -1e3), |cut| {
        let apart = shape.rotation.inverse() * (cut.centre - shape.centre);
        let floor = apart.y - cut.size.y * 0.5 + shape.size.y * 0.5;
        Vec3::new(radius, cut.size.x * 0.5, floor)
    })
}
