//! Mating planes are in GLB-local stud pitches, before grounding or rotation.
use glam::{Quat, Vec3};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Debug)]
pub struct Connector {
    #[serde(rename = "type")]
    pub kind: String,
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

#[derive(Deserialize)]
struct Kind {
    role: String,
    #[serde(rename = "heightMm", default)]
    height_mm: f32,
}

#[derive(Deserialize)]
struct Types {
    version: u32,
    #[serde(rename = "gridMm")]
    grid_mm: f32,
    types: HashMap<String, Kind>,
}

#[derive(Deserialize)]
struct Rule {
    plug: String,
    socket: String,
    rotation: Vec<String>,
    translation: Vec<String>,
    #[serde(rename = "stepDegrees")]
    step: f32,
}

#[derive(Deserialize)]
struct Rules {
    version: u32,
    rules: Vec<Rule>,
}

pub struct Connections {
    types: Types,
    rules: Vec<Rule>,
}

impl Default for Connections {
    fn default() -> Self {
        Self::parse(
            include_bytes!("../assets/bricklib/stud-types.json"),
            include_bytes!("../assets/bricklib/connections.json"),
        )
        .expect("bundled connector definitions")
    }
}

impl Connections {
    pub fn parse(types: &[u8], rules: &[u8]) -> Result<Self, String> {
        let types: Types = serde_json::from_slice(types).map_err(|e| e.to_string())?;
        let rules: Rules = serde_json::from_slice(rules).map_err(|e| e.to_string())?;
        if types.version != 1
            || rules.version != 1
            || types.grid_mm != 8.0
            || rules.rules.is_empty()
            || rules.rules.iter().any(|r| {
                !types.types.get(&r.plug).is_some_and(|k| k.role == "plug")
                    || !types
                        .types
                        .get(&r.socket)
                        .is_some_and(|k| k.role == "socket")
                    || !r.translation.is_empty()
                    || !(0.0..=360.0).contains(&r.step)
            })
        {
            return Err("Unsupported BrickLib connection definitions".into());
        }
        Ok(Self {
            types,
            rules: rules.rules,
        })
    }

    fn pair(&self, a: &str, b: &str) -> Option<&Rule> {
        self.rules
            .iter()
            .find(|r| (r.plug == a && r.socket == b) || (r.socket == a && r.plug == b))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub origin: Vec3,
    pub rotation: Quat,
}

struct Anchor<'a> {
    kind: &'a str,
    position: Vec3,
    normal: Vec3,
}

fn key(p: Vec3) -> [i32; 3] {
    (p * 1000.).round().as_ivec3().to_array()
}

pub struct Surface<'a> {
    rules: &'a Connections,
    anchors: HashMap<[i32; 3], Vec<Anchor<'a>>>,
}

impl<'a> Surface<'a> {
    pub fn new(rules: &'a Connections) -> Self {
        Self {
            rules,
            anchors: HashMap::new(),
        }
    }

    pub fn add(&mut self, pose: Pose, points: &'a [Connector]) {
        for c in points {
            let position = pose.origin + pose.rotation * Vec3::from(c.position);
            let normal = pose.rotation * Vec3::from(c.normal).normalize_or_zero();
            self.anchors.entry(key(position)).or_default().push(Anchor {
                kind: &c.kind,
                position,
                normal,
            });
        }
    }

    // Test the cursor ray against the visible contact planes. Ignore occupied
    // anchors. Rebuilding the index on scene changes also frees removed bricks.
    pub fn snap(
        &self,
        eye: Vec3,
        ray: Vec3,
        moving: &[Connector],
        center: Vec3,
        turns: i32,
    ) -> Option<Pose> {
        let mut best = None;
        let mut score = f32::INFINITY;
        for group in self.anchors.values() {
            for a in group {
                let Some(kind) = self.rules.types.types.get(a.kind) else {
                    continue;
                };
                let dot = ray.dot(a.normal);
                if dot >= -0.02 {
                    continue;
                }
                let face = a.position + a.normal * (kind.height_mm / self.rules.types.grid_mm);
                let distance = (face - eye).dot(a.normal) / dot;
                if distance <= 0. {
                    continue;
                }
                let delta = eye + ray * distance - face;
                if delta.length_squared() > 0.8 * 0.8 {
                    continue;
                }
                if group.iter().any(|other| {
                    other.normal.dot(a.normal) < -0.999
                        && self.rules.pair(a.kind, other.kind).is_some()
                }) {
                    continue;
                }
                for b in moving {
                    let Some(rule) = self.rules.pair(a.kind, &b.kind) else {
                        continue;
                    };
                    // Build outwards from exposed studs, never hang a brick from
                    // a recessed underside when pointing at the ground.
                    if a.kind == "antistud" && a.normal.y < -0.99 {
                        continue;
                    }
                    let n = Vec3::from(b.normal).normalize_or_zero();
                    if n == Vec3::ZERO {
                        continue;
                    }
                    let align = Quat::from_rotation_arc(n, -a.normal);
                    let angle = if rule.rotation.iter().any(|axis| axis == "axis") {
                        (turns as f32 * rule.step).to_radians()
                    } else {
                        0.
                    };
                    let rotation = Quat::from_axis_angle(a.normal, angle) * align;
                    let origin = a.position - rotation * Vec3::from(b.position);
                    // Among equally close points prefer the pose whose footprint
                    // is centred under the cursor, including even-width bricks.
                    let offset = origin + rotation * center - a.position - delta;
                    let lateral = offset - a.normal * offset.dot(a.normal);
                    let cost =
                        delta.length_squared() + 0.2 * lateral.length_squared() + 0.12 * distance;
                    if cost < score {
                        best = Some(Pose { origin, rotation });
                        score = cost;
                    }
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parts() -> HashMap<String, Vec<Connector>> {
        serde_json::from_slice(include_bytes!("../assets/bricklib/connectors.json")).unwrap()
    }
    const BASE: Pose = Pose {
        origin: Vec3::new(0., 1.2, 0.),
        rotation: Quat::IDENTITY,
    };

    #[test]
    fn stack_on_mating_plane_and_release_when_removed() {
        let p = parts();
        let rules = Connections::default();
        let mut scene = Surface::new(&rules);
        scene.add(BASE, &p["3005"]);
        let eye = Vec3::Y * 10.;
        let plate = scene
            .snap(eye, Vec3::NEG_Y, &p["3024"], Vec3::ZERO, 0)
            .unwrap();
        assert!(plate.origin.abs_diff_eq(Vec3::Y * 1.6, 0.0001));
        scene.add(plate, &p["3024"]);
        let tile = scene
            .snap(eye, Vec3::NEG_Y, &p["3070b"], Vec3::ZERO, 0)
            .unwrap();
        assert!(tile.origin.abs_diff_eq(Vec3::Y * 2., 0.0001));
        scene.add(tile, &p["3070b"]);
        assert!(
            scene
                .snap(eye, Vec3::NEG_Y, &p["3005"], Vec3::ZERO, 0)
                .is_none()
        );
        let mut removed = Surface::new(&rules);
        removed.add(BASE, &p["3005"]);
        assert!(
            removed
                .snap(eye, Vec3::NEG_Y, &p["3005"], Vec3::ZERO, 0)
                .is_some()
        );
    }

    #[test]
    fn side_stud_and_pin_are_not_interchangeable() {
        let p = parts();
        let rules = Connections::default();
        let mut scene = Surface::new(&rules);
        scene.add(BASE, &p["87087"]);
        let eye = Vec3::new(0., 0.7, 10.);
        let pose = scene
            .snap(eye, Vec3::NEG_Z, &p["3024"], Vec3::ZERO, 1)
            .unwrap();
        assert!(pose.origin.abs_diff_eq(Vec3::new(0., 0.7, 0.9), 0.0001));
        assert!(
            scene
                .snap(eye, Vec3::NEG_Z, &p["3673"], Vec3::ZERO, 0)
                .is_none()
        );
        let mut beam = Surface::new(&rules);
        beam.add(BASE, &p["3700"]);
        let pin = beam
            .snap(eye, Vec3::NEG_Z, &p["3673"], Vec3::ZERO, 0)
            .unwrap();
        assert!(pin.origin.abs_diff_eq(Vec3::new(0., 0.7, 0.5), 0.0001));
    }

    #[test]
    fn rectangular_bricks_and_rotations() {
        let p = parts();
        let rules = Connections::default();
        let mut scene = Surface::new(&rules);
        scene.add(BASE, &p["3001"]);
        assert_eq!(p["3001"].len(), 16);
        let pose = scene
            .snap(Vec3::Y * 10., Vec3::NEG_Y, &p["3001"], Vec3::ZERO, 1)
            .unwrap();
        assert!(pose.origin.abs_diff_eq(Vec3::Y * 2.4, 0.0001));
        assert!((pose.rotation * Vec3::X).abs_diff_eq(Vec3::NEG_Z, 0.0001));
        assert!(
            scene
                .snap(Vec3::splat(10.), Vec3::NEG_Y, &p["3001"], Vec3::ZERO, 0)
                .is_none()
        );
    }
}
