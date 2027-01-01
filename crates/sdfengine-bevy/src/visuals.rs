//! The meshes of a level that are drawn as they were modelled.

use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use sdfengine_core::{level::Visual, surface::Surface};

/// Whether the sky shows in something that is drawn as it was modelled.
pub fn mirrors(surface: &Surface) -> bool {
    surface.metallic > 0.0 || surface.roughness < 0.4
}

/// Its mesh, with what the images on it need, if it has any.
pub fn visual_mesh(visual: &Visual) -> Mesh {
    let mesh = plain_mesh(visual);
    if visual.uvs.is_empty() {
        return mesh;
    }
    let uvs: Vec<[f32; 2]> = visual.uvs.iter().map(Vec2::to_array).collect();
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents(visual))
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
}

/// Which way the images go across a mesh at each corner, for normal maps. The last part is the side on
/// which their upper edge is.
fn tangents(visual: &Visual) -> Vec<[f32; 4]> {
    let triangles = visual.positions.chunks_exact(3);
    let mut found = Vec::with_capacity(visual.positions.len());
    for ((p, uv), normals) in triangles
        .zip(visual.uvs.chunks_exact(3))
        .zip(visual.normals.chunks_exact(3))
    {
        let (a, b) = (p[1] - p[0], p[2] - p[0]);
        let (s, t) = (uv[1] - uv[0], uv[2] - uv[0]);
        let turned = s.perp_dot(t).signum();
        let across = (a * t.y - b * s.y) * turned;
        let up = -(b * s.x - a * t.x) * turned;
        for &normal in normals {
            let across = across.reject_from_normalized(normal);
            let across = across.normalize_or(normal.any_orthonormal_vector());
            let side = normal.cross(across).dot(up);
            found.push(
                across
                    .extend(if side < 0.0 { -1.0 } else { 1.0 })
                    .to_array(),
            );
        }
    }
    found
}

fn plain_mesh(visual: &Visual) -> Mesh {
    let normals: Vec<[f32; 3]> = visual.normals.iter().map(Vec3::to_array).collect();
    let positions: Vec<[f32; 3]> = visual.positions.iter().map(Vec3::to_array).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_go_across_and_up() {
        // Images start at their upper left corner, so v goes down.
        let mut visual = Visual {
            flammable: 0.0,
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![Vec2::Y, Vec2::ONE, Vec2::ZERO],
            surface: Surface::default(),
            mirrored: None,
            slab: None,
            attached_to: None,
        };
        assert_eq!(tangents(&visual), [[1.0, 0.0, 0.0, 1.0]; 3]);
        // Mirrored.
        visual.uvs = vec![Vec2::ONE, Vec2::Y, Vec2::X];
        assert_eq!(tangents(&visual), [[-1.0, 0.0, 0.0, -1.0]; 3]);
    }
}
