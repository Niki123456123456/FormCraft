use crate::{
    import::{ImportFiles, ImportedModel, Imports},
    ui::Workspace,
    viewport::ModelCamera,
};
use bevy::{prelude::*, window::PrimaryWindow};
use formcraft::catalog::Catalog;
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
    target: Option<Vec3>,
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
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut gizmos: Gizmos,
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
        .and_then(|p| camera.0.viewport_to_world(camera.1, p).ok())
        .and_then(grid_point);
    if buttons.just_pressed(MouseButton::Left)
        && !keys.pressed(KeyCode::ShiftLeft)
        && library.target.is_none()
    {
        library.target = hover;
    }
    let point = library.target.or(hover);
    if let Some(p) = point {
        gizmos.cube(
            Transform::from_translation(p + Vec3::Y * 0.02).with_scale(Vec3::new(1., 0.04, 1.)),
            Color::srgb(0.45, 1., 0.69),
        );
    }
    let Some(root) = library.preview.as_ref().and_then(|m| m.root) else {
        return;
    };
    let Ok((mut transform, mut visibility, offset)) = roots.get_mut(root) else {
        return;
    };
    let Some(p) = point else {
        *visibility = Visibility::Hidden;
        return;
    };
    transform.translation = p + offset.0;
    *visibility = Visibility::Inherited;
    if library.target.take().is_some() {
        commands.entity(root).remove::<BrickOffset>();
        imports.models.push(library.preview.take().unwrap());
        library.selected = None;
    }
}
