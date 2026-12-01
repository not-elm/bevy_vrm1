use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize};

/// Supported glTF extensions on a spring joint.
#[derive(Serialize, Deserialize, Default, Copy, Clone, Debug)]
pub struct SpringJointExtensions {
    #[serde(
        rename = "VRMC_springBone_limit",
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_limit"
    )]
    pub spring_bone_limit: Option<SpringBoneLimitExtension>,
}

impl SpringJointExtensions {
    pub(crate) fn is_empty(&self) -> bool {
        self.spring_bone_limit.is_none()
    }
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
pub struct SpringBoneLimitExtension {
    #[serde(rename = "specVersion")]
    version: Version,
    pub limit: SpringBoneLimit,
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
enum Version {
    #[serde(rename = "1.0")]
    V1,
}

fn deserialize_optional_limit<'de, D: Deserializer<'de>>(
    deserializer: D
) -> Result<Option<SpringBoneLimitExtension>, D::Error> {
    // An optional extension with an unknown version or invalid payload does
    // not invalidate the base spring bone.
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// Angular range of a simulated spring joint, in radians.
#[derive(Serialize, Deserialize, Component, Reflect, Copy, Clone, Debug, PartialEq)]
#[reflect(Component)]
#[serde(rename_all = "camelCase", try_from = "LimitFields")]
pub enum SpringBoneLimit {
    Cone(AngleLimit),
    Hinge(AngleLimit),
    Spherical(SphericalLimit),
}

#[derive(Serialize, Deserialize, Reflect, Copy, Clone, Debug, PartialEq)]
pub struct AngleLimit {
    pub angle: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 4]>,
}

#[derive(Serialize, Deserialize, Reflect, Copy, Clone, Debug, PartialEq)]
pub struct SphericalLimit {
    pub pitch: f32,
    pub yaw: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 4]>,
}

#[derive(Deserialize)]
struct LimitFields {
    cone: Option<AngleLimit>,
    hinge: Option<AngleLimit>,
    spherical: Option<SphericalLimit>,
}

impl TryFrom<LimitFields> for SpringBoneLimit {
    type Error = &'static str;

    fn try_from(fields: LimitFields) -> Result<Self, Self::Error> {
        let limit = match (fields.cone, fields.hinge, fields.spherical) {
            (Some(cone), None, None) => Self::Cone(cone),
            (None, Some(hinge), None) => Self::Hinge(hinge),
            (None, None, Some(spherical)) => Self::Spherical(spherical),
            _ => return Err("expected one spring bone limit shape"),
        };
        if limit
            .rotation()
            .is_some_and(|rotation| !Quat::from_array(rotation).is_normalized())
        {
            return Err("expected a unit spring bone limit rotation");
        }
        Ok(limit)
    }
}

// See VRMC_springBone_limit-1.0, Appendix: Reference Implementations.
const AXIS_EPSILON_SQUARED: f32 = f32::EPSILON * f32::EPSILON;

impl SpringBoneLimit {
    fn rotation(&self) -> Option<[f32; 4]> {
        match self {
            Self::Cone(limit) | Self::Hinge(limit) => limit.rotation,
            Self::Spherical(limit) => limit.rotation,
        }
    }

    pub(crate) fn in_world(
        &self,
        rest_rotation: Quat,
        bone_axis: Vec3,
    ) -> WorldSpringLimit {
        let alignment = rotation_arc(Vec3::Y, bone_axis, || Vec3::X);
        let offset = self.rotation().map_or(Quat::IDENTITY, |rotation| {
            Quat::from_array(rotation).normalize()
        });
        let rotation = (rest_rotation * alignment * offset).normalize();
        let shape = match self {
            Self::Cone(limit) => {
                let (sin, cos) = limit.angle.clamp(0.0, PI).sin_cos();
                LimitShape::Cone {
                    sin: sin.max(0.0),
                    cos,
                }
            }
            Self::Hinge(limit) => LimitShape::Hinge(limit.angle.clamp(0.0, PI)),
            Self::Spherical(limit) => LimitShape::Spherical {
                pitch: limit.pitch.clamp(0.0, PI),
                yaw: limit.yaw.clamp(0.0, FRAC_PI_2),
            },
        };
        WorldSpringLimit { rotation, shape }
    }
}

pub(crate) struct WorldSpringLimit {
    rotation: Quat,
    shape: LimitShape,
}

enum LimitShape {
    Cone { sin: f32, cos: f32 },
    Hinge(f32),
    Spherical { pitch: f32, yaw: f32 },
}

impl WorldSpringLimit {
    pub(crate) fn constrain(
        &self,
        direction: Vec3,
    ) -> Vec3 {
        let local = (self.rotation.conjugate() * direction)
            .try_normalize()
            .unwrap_or(Vec3::Y);
        self.rotation * self.shape.constrain(local)
    }
}

impl LimitShape {
    fn constrain(
        &self,
        direction: Vec3,
    ) -> Vec3 {
        match *self {
            Self::Cone { sin, cos } => {
                let horizontal = Vec3::new(direction.x, 0.0, direction.z);
                let horizontal_squared = horizontal.length_squared();
                // Use the lateral component near either pole, where y can
                // round to ±1 even though the direction is off-axis.
                let inside = if cos > FRAC_1_SQRT_2 {
                    direction.y >= 0.0 && horizontal_squared <= sin * sin
                } else if cos < -FRAC_1_SQRT_2 {
                    direction.y >= 0.0 || horizontal_squared >= sin * sin
                } else {
                    direction.y >= cos
                };
                if inside {
                    return direction;
                }
                let azimuth = if horizontal_squared > AXIS_EPSILON_SQUARED {
                    horizontal.normalize()
                } else {
                    Vec3::Z
                };
                azimuth * sin + Vec3::Y * cos
            }
            Self::Hinge(angle) => {
                let pitch = pitch(direction).clamp(-angle, angle);
                let (sin, cos) = pitch.sin_cos();
                Vec3::new(0.0, cos, sin)
            }
            Self::Spherical {
                pitch: max_pitch,
                yaw: max_yaw,
            } => {
                let pitch = pitch(direction).clamp(-max_pitch, max_pitch);
                let yaw = direction.x.clamp(-1.0, 1.0).asin().clamp(-max_yaw, max_yaw);
                let (sin_pitch, cos_pitch) = pitch.sin_cos();
                let (sin_yaw, cos_yaw) = yaw.sin_cos();
                Vec3::new(sin_yaw, cos_yaw * cos_pitch, cos_yaw * sin_pitch)
            }
        }
    }
}

pub(super) fn rotation_arc(
    from: Vec3,
    to: Vec3,
    opposite_axis: impl FnOnce() -> Vec3,
) -> Quat {
    let dot = from.dot(to);
    let cross = from.cross(to);
    let cross_squared = cross.length_squared();
    if dot < 0.0 && cross_squared <= AXIS_EPSILON_SQUARED {
        let axis = opposite_axis();
        return Quat::from_xyzw(axis.x, axis.y, axis.z, 0.0);
    }
    // For unit vectors, |cross|² = (1 - dot)(1 + dot). This avoids
    // cancellation near the antiparallel direction.
    let w = if dot < 0.0 {
        cross_squared / (1.0 - dot)
    } else {
        1.0 + dot
    };
    Quat::from_xyzw(cross.x, cross.y, cross.z, w).normalize()
}

fn pitch(direction: Vec3) -> f32 {
    if direction.y * direction.y + direction.z * direction.z <= AXIS_EPSILON_SQUARED {
        // The hinge projection is undefined along either X axis.
        0.0
    } else if direction.y < 0.0 && direction.z.abs() <= f32::EPSILON {
        // Choose the positive-Z boundary for the negative-Y direction.
        PI
    } else {
        direction.z.atan2(direction.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::VRMCSpringBone;
    use serde_json::json;

    const ANGLE: f32 = PI / 4.0;
    const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;

    fn assert_dir(
        actual: Vec3,
        expected: Vec3,
    ) {
        assert!(actual.abs_diff_eq(expected, 1e-5), "{actual} != {expected}");
        assert!((actual.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn limits_project_to_the_specified_singular_directions() {
        let angle = AngleLimit {
            angle: ANGLE,
            rotation: None,
        };
        let cone = SpringBoneLimit::Cone(angle).in_world(Quat::IDENTITY, Vec3::Y);
        let hinge = SpringBoneLimit::Hinge(angle).in_world(Quat::IDENTITY, Vec3::Y);
        let spherical = SpringBoneLimit::Spherical(SphericalLimit {
            pitch: ANGLE,
            yaw: ANGLE,
            rotation: None,
        })
        .in_world(Quat::IDENTITY, Vec3::Y);
        let positive_z_boundary = Vec3::new(0.0, DIAGONAL, DIAGONAL);

        for limit in [&cone, &hinge, &spherical] {
            assert_dir(limit.constrain(Vec3::NEG_Y), positive_z_boundary);
            assert_dir(
                limit.constrain(Vec3::NEG_Z),
                Vec3::new(0.0, DIAGONAL, -DIAGONAL),
            );
        }
        for sign in [-1.0, 1.0] {
            assert_dir(hinge.constrain(Vec3::X * sign), Vec3::Y);
            assert_dir(
                spherical.constrain(Vec3::X * sign),
                Vec3::new(sign * DIAGONAL, DIAGONAL, 0.0),
            );
        }
        assert_dir(
            spherical.constrain(Vec3::new(1.0, -0.5, 0.5)),
            Vec3::new(DIAGONAL, 0.5, 0.5),
        );
    }

    #[test]
    fn an_antiparallel_rest_axis_uses_the_x_flip_before_the_local_offset() {
        let parent_and_rest = Quat::from_rotation_y(0.7);
        let flip_x = Quat::from_xyzw(1.0, 0.0, 0.0, 0.0);
        let offset = Quat::from_rotation_z(ANGLE);
        let limit = SpringBoneLimit::Cone(AngleLimit {
            angle: 0.0,
            rotation: Some(offset.to_array()),
        })
        .in_world(parent_and_rest, Vec3::NEG_Y);

        assert_dir(
            limit.constrain(Vec3::X),
            parent_and_rest * flip_x * offset * Vec3::Y,
        );
    }

    #[test]
    fn narrow_limits_and_small_rotations_keep_the_lateral_direction() {
        let limit = SpringBoneLimit::Cone(AngleLimit {
            angle: 0.0,
            rotation: None,
        })
        .in_world(Quat::IDENTITY, Vec3::Y);
        let near_y = Vec3::new(0.0001, 1.0, 0.0).normalize();
        assert_dir(limit.constrain(near_y), Vec3::Y);
        let hemisphere = SpringBoneLimit::Cone(AngleLimit {
            angle: FRAC_PI_2,
            rotation: None,
        })
        .in_world(Quat::IDENTITY, Vec3::Y);
        assert_dir(hemisphere.constrain(Vec3::new(1.0, -0.0001, 0.0)), Vec3::X);
        for target in [near_y, -near_y] {
            let rotation = rotation_arc(Vec3::Y, target, || Vec3::X);
            assert_dir(rotation * Vec3::Y, target);
        }
    }

    #[test]
    fn optional_limits_parse_without_discarding_other_spring_joints() {
        let valid = [
            json!({"cone": {"angle": 0.1}}),
            json!({"hinge": {"angle": 0.2, "rotation": [0, 0, 0, 1]}}),
            json!({"spherical": {"pitch": 0.3, "yaw": 0.4}, "extras": {}}),
        ];
        let model: VRMCSpringBone = serde_json::from_value(json!({
            "specVersion": "1.0",
            "springs": [{
                "joints": [
                    {"node": 0, "extensions": {"VRMC_springBone_limit": {"specVersion": "1.0", "limit": valid[0]}}},
                    {"node": 1, "extensions": {"VRMC_springBone_limit": {"specVersion": "1.0", "limit": valid[1]}}},
                    {"node": 2, "extensions": {"VRMC_springBone_limit": {"specVersion": "1.0", "limit": valid[2]}}},
                    {"node": 3, "extensions": {"VRMC_springBone_limit": {"specVersion": "2.0", "limit": valid[0]}}},
                    {"node": 4, "extensions": {"VRMC_springBone_limit": {"specVersion": "1.0", "limit": {"cone": {"angle": 0.1}, "hinge": {"angle": 0.2}}}}},
                    {"node": 5},
                ]
            }],
        })).unwrap();
        let limits: Vec<_> = model.springs[0]
            .joints
            .iter()
            .map(|joint| {
                joint
                    .extensions
                    .spring_bone_limit
                    .map(|extension| extension.limit)
            })
            .collect();
        assert!(matches!(
            limits.as_slice(),
            [
                Some(SpringBoneLimit::Cone(_)),
                Some(SpringBoneLimit::Hinge(_)),
                Some(SpringBoneLimit::Spherical(_)),
                None,
                None,
                None,
            ]
        ));
    }
}
