use crate::{
    import::{ImportFiles, ImportedModel, Imports},
    ui::Workspace,
    viewport::ModelCamera,
};
use bevy::{prelude::*, window::PrimaryWindow};
use formcraft::{
    catalog::Catalog,
    snapping::{Connections, Pose, Surface},
};
use std::sync::{Arc, Mutex};

const BASE: &str = "https://raw.githubusercontent.com/Niki123456123456/BrickLib/main/bricks";
type Response = std::result::Result<Vec<u8>, String>;

// Each request has its own mailbox. A cancelled request cannot replace a newer selection.
struct Download(Arc<Mutex<Option<Response>>>);
impl Download {
    fn start(path: &str) -> Self {
        let slot = Arc::new(Mutex::new(None));
        let out = slot.clone();
        let url = format!("{BASE}/{path}");
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let result = fetch(&url).await;
            *out.lock().unwrap() = Some(result);
        });
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let result = std::process::Command::new("curl")
                .args(["-fsSL", "--max-time", "90", &url])
                .output()
                .map_err(|e| e.to_string())
                .and_then(|output| {
                    if output.status.success() {
                        Ok(output.stdout)
                    } else {
                        Err(String::from_utf8_lossy(&output.stderr).into_owned())
                    }
                });
            *out.lock().unwrap() = Some(result);
        });
        Self(slot)
    }
    fn take(&self) -> Option<Response> {
        self.0.lock().unwrap().take()
    }
}

#[cfg(target_arch = "wasm32")]
async fn fetch(url: &str) -> Response {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let window = web_sys::window().ok_or("Browser unavailable")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|_| "Cannot reach BrickLib")?
        .unchecked_into();
    if !response.ok() {
        return Err(format!("BrickLib returned HTTP {}", response.status()));
    }
    let buffer = JsFuture::from(response.array_buffer().map_err(|_| "Invalid response")?)
        .await
        .map_err(|_| "Download interrupted")?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

#[derive(Resource, Default)]
pub struct Library {
    pub catalog: Catalog,
    pub search: String,
    pub error: Option<String>,
    pub selected: Option<String>,
    request: Option<Download>,
    pub preview: Option<ImportedModel>,
    target: Option<Ray3d>,
    definitions: Option<(Download, Download)>,
    connections: Connections,
    turns: i32,
    pub snapped: bool,
}

impl Library {
    pub fn reload(&mut self) {
        self.error = None;
        self.request = Some(Download::start("catalog.json"));
    }

    pub fn select(&mut self, id: Option<String>, commands: &mut Commands, files: &ImportFiles) {
        if let Some(model) = self.preview.take() {
            model.remove(commands, files);
        }
        self.error = None;
        self.target = None;
        self.turns = 0;
        self.snapped = false;
        self.request = id
            .as_ref()
            .map(|id| Download::start(&format!("3d_models/{id}.glb")));
        self.selected = id;
    }
}

pub fn startup(mut library: ResMut<Library>) {
    library.reload();
}

pub fn receive(
    mut library: ResMut<Library>,
    mut imports: ResMut<Imports>,
    files: Res<ImportFiles>,
    server: Res<AssetServer>,
) {
    if let Some((types, rules)) = &library.definitions {
        let mut types = types.0.lock().unwrap();
        let mut rules = rules.0.lock().unwrap();
        if types.is_some() && rules.is_some() {
            let data = types.take().unwrap().and_then(|t| {
                rules
                    .take()
                    .unwrap()
                    .and_then(|r| Connections::parse(&t, &r))
            });
            drop(types);
            drop(rules);
            library.definitions = None;
            match data {
                Ok(data) => library.connections = data,
                Err(error) => warn!("Using bundled BrickLib definitions: {error}"),
            }
        }
    }
    let Some(result) = library.request.as_ref().and_then(Download::take) else {
        return;
    };
    library.request = None;
    let result = result.and_then(|bytes| {
        if let Some(id) = &library.selected {
            let name = format!("{id} · {}", library.catalog.bricks[id].name);
            library.preview = Some(imports.load(name, bytes, &files, &server, true)?);
        } else {
            library.catalog = Catalog::parse(&bytes)?;
            if library.catalog.inline_connectors {
                library.definitions = Some((
                    Download::start("stud-types.json"),
                    Download::start("connections.json"),
                ));
            }
        }
        Ok(())
    });
    if let Err(error) = result {
        library.error = Some(error);
        library.selected = None;
        library.target = None;
    }
}

#[derive(Component)]
pub struct BrickOffset(pub Vec3);

#[derive(Component)]
pub struct PlacedBrick(pub String);

fn grid_point(ray: Ray3d) -> Option<Vec3> {
    let distance = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
    let p = ray.get_point(distance);
    let point = Vec3::new(p.x.round(), 0., p.z.round());
    (point.abs().max_element() <= 50.).then_some(point)
}

#[allow(clippy::too_many_arguments)]
pub fn place(
    mut commands: Commands,
    mut library: ResMut<Library>,
    mut imports: ResMut<Imports>,
    files: Res<ImportFiles>,
    state: Res<Workspace>,
    camera: Single<(&Camera, &GlobalTransform), With<ModelCamera>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut roots: Query<(&mut Transform, &mut Visibility, &BrickOffset)>,
    placed: Query<(&Transform, &PlacedBrick), Without<BrickOffset>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if library.selected.is_none() {
        return;
    }
    let error = library.preview.as_ref().and_then(|m| m.error.clone());
    if keys.just_pressed(KeyCode::Escape) || error.is_some() {
        library.select(None, &mut commands, &files);
        library.error = error;
        return;
    }
    let hover = window
        .cursor_position()
        .filter(|p| state.in_viewport(*p, window.scale_factor()))
        .and_then(|p| camera.0.viewport_to_world(camera.1, p).ok());
    if keys.just_pressed(KeyCode::KeyR) && hover.is_some() {
        library.turns = (library.turns + 1) % 4;
    }
    if buttons.just_pressed(MouseButton::Left)
        && !keys.pressed(KeyCode::ShiftLeft)
        && library.target.is_none()
    {
        library.target = hover;
    }
    let ray = library.target.or(hover);
    let Some(root) = library.preview.as_ref().and_then(|m| m.root) else {
        return;
    };
    let Ok((mut transform, mut visibility, offset)) = roots.get_mut(root) else {
        return;
    };
    let Some(ray) = ray else {
        *visibility = Visibility::Hidden;
        library.snapped = false;
        return;
    };
    let id = library.selected.as_ref().unwrap();
    let points = &library.catalog.bricks[id].connectors;
    let snap = if !points.is_empty()
        && !keys.pressed(KeyCode::AltLeft)
        && !keys.pressed(KeyCode::AltRight)
    {
        let mut surface = Surface::new(&library.connections);
        for (root, brick) in &placed {
            surface.add(
                Pose {
                    origin: root.translation,
                    rotation: root.rotation,
                },
                &library.catalog.bricks[&brick.0].connectors,
            );
        }
        surface.snap(ray.origin, *ray.direction, points, -offset.0, library.turns)
    } else {
        None
    };
    library.snapped = snap.is_some();
    let Some(pose) = snap.or_else(|| {
        let rotation = Quat::from_rotation_y(library.turns as f32 * std::f32::consts::FRAC_PI_2);
        grid_point(ray).map(|p| Pose {
            origin: p + rotation * offset.0,
            rotation,
        })
    }) else {
        library.target = None;
        *visibility = Visibility::Hidden;
        return;
    };
    transform.translation = pose.origin;
    transform.rotation = pose.rotation;
    *visibility = Visibility::Inherited;
    if library.target.take().is_some() {
        let id = library.selected.take().unwrap();
        commands
            .entity(root)
            .remove::<BrickOffset>()
            .insert(PlacedBrick(id));
        imports.models.push(library.preview.take().unwrap());
    }
}
