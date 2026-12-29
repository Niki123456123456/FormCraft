//! Local files are exposed to Bevy through an in-memory asset source, so GLB
//! loading keeps Bevy's materials, textures, node names, and transforms intact.
use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    gltf::{Gltf, GltfLoaderSettings},
    prelude::*,
};
use formcraft::validate_glb;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Resource)]
pub struct ImportFiles(pub bevy::asset::io::memory::Dir);
#[derive(Resource, Default, Clone)]
pub struct ImportQueue(pub Arc<Mutex<Vec<(String, Vec<u8>)>>>);
#[derive(Resource, Default)]
pub struct Imports {
    pub models: Vec<ImportedModel>,
    pub next_id: u64,
    pub error: Option<String>,
}
pub struct ImportedModel {
    pub name: String,
    pub handle: Handle<Gltf>,
    pub root: Option<Entity>,
    pub error: Option<String>,
    pub path: String,
    brick: bool,
}
#[derive(Component)]
pub struct NeedsGrounding(pub bool);

impl ImportedModel {
    pub fn remove(self, commands: &mut Commands, files: &ImportFiles) {
        if let Some(root) = self.root {
            commands.entity(root).despawn();
        }
        files.0.remove_asset(Path::new(&self.path));
    }
}

pub fn pick_files(queue: ImportQueue) {
    let future = async move {
        if let Some(files) = rfd::AsyncFileDialog::new()
            .add_filter("Binary glTF", &["glb"])
            .pick_files()
            .await
        {
            for file in files {
                let name = file.file_name();
                let bytes = file.read().await;
                queue.0.lock().unwrap().push((name, bytes));
            }
        }
    };
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(future);
    #[cfg(not(target_arch = "wasm32"))]
    bevy::tasks::IoTaskPool::get().spawn(future).detach();
}

pub fn receive_files(
    queue: Res<ImportQueue>,
    files: Res<ImportFiles>,
    server: Res<AssetServer>,
    mut imports: ResMut<Imports>,
) {
    let incoming = std::mem::take(&mut *queue.0.lock().unwrap());
    for (name, bytes) in incoming {
        match imports.load(name.clone(), bytes, &files, &server, false) {
            Ok(model) => {
                imports.models.push(model);
                imports.error = None;
            }
            Err(error) => imports.error = Some(format!("{name}: {error}")),
        }
    }
}

impl Imports {
    pub fn load(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        files: &ImportFiles,
        server: &AssetServer,
        brick: bool,
    ) -> std::result::Result<ImportedModel, String> {
        validate_glb(&bytes)?;
        let path = format!("model-{}.glb", self.next_id);
        self.next_id += 1;
        files.0.insert_asset(Path::new(&path), bytes);
        let handle = server
            .load_builder()
            .with_settings(|settings: &mut GltfLoaderSettings| {
                settings.load_cameras = false;
                settings.load_lights = false;
            })
            .load(format!("import://{path}"));
        Ok(ImportedModel {
            brick,
            name,
            handle,
            root: None,
            error: None,
            path,
        })
    }
}

pub fn finish_imports(
    mut commands: Commands,
    mut imports: ResMut<Imports>,
    mut library: ResMut<crate::bricks::Library>,
    gltfs: Res<Assets<Gltf>>,
    server: Res<AssetServer>,
) {
    for model in imports.models.iter_mut().chain(library.preview.iter_mut()) {
        if model.root.is_some() || model.error.is_some() {
            continue;
        }
        if let LoadState::Failed(error) = server.load_state(model.handle.id()) {
            model.error = Some(error.to_string());
            continue;
        }
        match server.recursive_dependency_load_state(model.handle.id()) {
            RecursiveDependencyLoadState::Failed(error) => {
                model.error = Some(error.to_string());
                continue;
            }
            RecursiveDependencyLoadState::Loaded => {}
            _ => continue,
        }
        if let Some(gltf) = gltfs.get(&model.handle) {
            if let Some(scene) = gltf
                .default_scene
                .clone()
                .or_else(|| gltf.scenes.first().cloned())
            {
                model.root = Some(
                    commands
                        .spawn((
                            Name::new(model.name.clone()),
                            WorldAssetRoot(scene),
                            // BrickLib stores metres. One 8 mm stud pitch equals one grid unit.
                            Transform::from_scale(Vec3::splat(if model.brick { 125. } else { 1. })),
                            if model.brick {
                                Visibility::Hidden
                            } else {
                                Visibility::Inherited
                            },
                            NeedsGrounding(model.brick),
                        ))
                        .id(),
                );
            } else {
                model.error = Some("No renderable scene found in this GLB.".into());
            }
        }
    }
}
