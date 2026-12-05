use crate::ui::Workspace;
use bevy::{
    asset::embedded_asset,
    mesh::{Indices, PrimitiveTopology},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ViewRendering {
    #[default]
    Material,
    Wireframe,
}

impl ViewRendering {
    pub fn label(self) -> &'static str {
        match self {
            Self::Material => "Material",
            Self::Wireframe => "Wireframe",
        }
    }
}

pub struct ViewRenderingPlugin;

impl Plugin for ViewRenderingPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "wireframe.wesl");
        app.add_plugins(MaterialPlugin::<WireMaterial>::default())
            .add_systems(Update, apply_view_rendering);
    }
}

// Reuse StandardMaterial's texture/vertex alpha, UV transforms and alpha mode.
// The fragment extension only replaces RGB, so masked textures retain holes.
type WireMaterial = ExtendedMaterial<StandardMaterial, WireframeTint>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
struct WireframeTint {}

impl MaterialExtension for WireframeTint {
    fn fragment_shader() -> ShaderRef {
        "embedded://formcraft/wireframe.wesl".into()
    }
}

#[derive(Component)]
struct WireframeView {
    original_mesh: Handle<Mesh>,
    original_material: Handle<StandardMaterial>,
    wire_mesh: Handle<Mesh>,
    wire_material: Handle<WireMaterial>,
    active: bool,
}

#[allow(clippy::type_complexity)]
fn apply_view_rendering(
    mut commands: Commands,
    state: Res<Workspace>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<Assets<StandardMaterial>>,
    mut wire_materials: ResMut<Assets<WireMaterial>>,
    mut models: Query<(
        Entity,
        &mut Mesh3d,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&mut WireframeView>,
    )>,
) {
    let wireframe = state.rendering == ViewRendering::Wireframe;
    for (entity, mut mesh, material, saved) in &mut models {
        if let Some(mut saved) = saved {
            if saved.active == wireframe {
                continue;
            }
            if wireframe {
                mesh.0 = saved.wire_mesh.clone();
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert(MeshMaterial3d(saved.wire_material.clone()));
            } else {
                mesh.0 = saved.original_mesh.clone();
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<WireMaterial>>()
                    .insert(MeshMaterial3d(saved.original_material.clone()));
            }
            saved.active = wireframe;
        } else if wireframe {
            let Some(material) = material else { continue };
            let (Some(source), Some(base)) = (meshes.get(&mesh.0), materials.get(&material.0))
            else {
                continue;
            };
            let lines = edge_mesh(source);
            let wire_mesh = meshes.add(lines);
            let wire_material = wire_materials.add(ExtendedMaterial {
                base: StandardMaterial {
                    unlit: true,
                    cull_mode: None,
                    ..base.clone()
                },
                extension: WireframeTint {},
            });
            let saved = WireframeView {
                original_mesh: mesh.0.clone(),
                original_material: material.0.clone(),
                wire_mesh: wire_mesh.clone(),
                wire_material: wire_material.clone(),
                active: true,
            };
            mesh.0 = wire_mesh;
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((MeshMaterial3d(wire_material), saved));
        }
    }
}

// Explicit line geometry works on WebGL2; polygon-mode wireframes do not.
fn edge_mesh(source: &Mesh) -> Mesh {
    let indices: Vec<u32> = source.indices().map_or_else(
        || (0..source.count_vertices() as u32).collect(),
        |indices| indices.iter().map(|index| index as u32).collect(),
    );
    let mut edges = BTreeSet::new();
    let mut edge = |a: u32, b: u32| {
        if a != b
            && (a as usize) < source.count_vertices()
            && (b as usize) < source.count_vertices()
        {
            edges.insert((a.min(b), a.max(b)));
        }
    };
    match source.primitive_topology() {
        PrimitiveTopology::TriangleList => {
            for triangle in indices.chunks_exact(3) {
                edge(triangle[0], triangle[1]);
                edge(triangle[1], triangle[2]);
                edge(triangle[2], triangle[0]);
            }
        }
        PrimitiveTopology::TriangleStrip => {
            for triangle in indices.windows(3) {
                if triangle
                    .iter()
                    .any(|&i| i as usize >= source.count_vertices())
                {
                    continue;
                }
                edge(triangle[0], triangle[1]);
                edge(triangle[1], triangle[2]);
                edge(triangle[2], triangle[0]);
            }
        }
        PrimitiveTopology::LineStrip => {
            for line in indices.windows(2) {
                edge(line[0], line[1]);
            }
        }
        _ => return source.clone(),
    }
    let mut mesh = Mesh::new(PrimitiveTopology::LineList, source.asset_usage);
    for (attribute, values) in source.attributes() {
        mesh.insert_attribute(attribute.clone(), values.clone());
    }
    mesh.insert_indices(Indices::U32(
        edges.into_iter().flat_map(|(a, b)| [a, b]).collect(),
    ));
    if let Some(targets) = source.morph_targets() {
        mesh.set_morph_targets(targets.clone());
    }
    mesh
}
