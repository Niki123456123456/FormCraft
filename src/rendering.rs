use crate::ui::Workspace;
use bevy::{
    asset::embedded_asset,
    mesh::{
        Indices, MeshVertexBufferLayoutRef, PrimitiveTopology, morph::MorphWeights,
        skinning::SkinnedMesh,
    },
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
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
struct WireframeTint {
    #[uniform(100)]
    color: LinearRgba,
}

impl MaterialExtension for WireframeTint {
    fn fragment_shader() -> ShaderRef {
        "embedded://formcraft/wireframe.wesl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if matches!(
            descriptor.primitive.topology,
            PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip
        ) && let Some(depth) = &mut descriptor.depth_stencil
        {
            // Reverse-Z: push the fill away by its pixel depth slope so the
            // coplanar edge lines stay continuous, even on oblique surfaces.
            depth.bias.slope_scale = -1.0;
        }
        Ok(())
    }
}

#[derive(Component)]
struct WireframeView {
    original_material: Handle<StandardMaterial>,
    surface_material: Handle<WireMaterial>,
    edges: Entity,
    active: bool,
}

// Render helpers stay out of the model hierarchy and mode-switching query.
#[derive(Component)]
pub struct WireframeEdges;

#[allow(clippy::type_complexity)]
fn apply_view_rendering(
    mut commands: Commands,
    state: Res<Workspace>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<Assets<StandardMaterial>>,
    mut wire_materials: ResMut<Assets<WireMaterial>>,
    mut models: Query<
        (
            Entity,
            &Mesh3d,
            Option<&MeshMaterial3d<StandardMaterial>>,
            Option<&mut WireframeView>,
            Option<&SkinnedMesh>,
            Option<&MorphWeights>,
        ),
        Without<WireframeEdges>,
    >,
) {
    let wireframe = state.rendering == ViewRendering::Wireframe;
    for (entity, mesh, material, saved, skin, morph) in &mut models {
        if let Some(mut saved) = saved {
            if saved.active == wireframe {
                continue;
            }
            if wireframe {
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert(MeshMaterial3d(saved.surface_material.clone()));
            } else {
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<WireMaterial>>()
                    .insert(MeshMaterial3d(saved.original_material.clone()));
            }
            commands.entity(saved.edges).insert(if wireframe {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            saved.active = wireframe;
        } else if wireframe {
            let Some(material) = material else { continue };
            let (Some(source), Some(base)) = (meshes.get(&mesh.0), materials.get(&material.0))
            else {
                continue;
            };
            let lines = edge_mesh(source);
            let surface_depth_bias = match source.primitive_topology() {
                PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip => -2.0,
                _ => 0.0,
            };
            let wire_mesh = meshes.add(lines);
            let surface_material = wire_materials.add(ExtendedMaterial {
                base: StandardMaterial {
                    unlit: true,
                    // Offset the triangle fill behind the edges. WebGL does
                    // not allow depth bias on LineList pipelines themselves.
                    depth_bias: surface_depth_bias,
                    ..base.clone()
                },
                extension: WireframeTint {
                    color: LinearRgba::new(0.65, 0.65, 0.65, 1.0),
                },
            });
            let edge_material = wire_materials.add(ExtendedMaterial {
                base: StandardMaterial {
                    unlit: true,
                    cull_mode: None,
                    depth_bias: 0.0,
                    ..base.clone()
                },
                extension: WireframeTint {
                    color: LinearRgba::BLACK,
                },
            });
            let mut edges = commands.spawn((
                WireframeEdges,
                Mesh3d(wire_mesh),
                MeshMaterial3d(edge_material),
                Transform::default(),
                Visibility::Inherited,
                ChildOf(entity),
            ));
            if let Some(skin) = skin {
                edges.insert(skin.clone());
            }
            if let Some(morph) = morph {
                edges.insert(morph.clone());
            }
            let saved = WireframeView {
                original_material: material.0.clone(),
                surface_material: surface_material.clone(),
                edges: edges.id(),
                active: true,
            };
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((MeshMaterial3d(surface_material), saved));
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
