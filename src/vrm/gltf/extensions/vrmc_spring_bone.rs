use bevy::prelude::*;
use serde::{Deserialize, Serialize};

pub use crate::vrm::spring_bone::limit::{
    AngleLimit, SphericalLimit, SpringBoneLimit, SpringBoneLimitExtension, SpringJointExtensions,
};

#[derive(Serialize, Deserialize)]
pub struct VRMCSpringBone {
    /// Represents the specification version of the `VRMC_springBone` extension.
    #[serde(rename = "specVersion")]
    pub spec_version: String,

    /// [Collider]
    #[serde(default)]
    pub colliders: Vec<Collider>,

    /// [`ColliderGroup`]
    #[serde(rename = "colliderGroups", default)]
    pub collider_groups: Vec<ColliderGroup>,

    /// [Spring]
    #[serde(default)]
    pub springs: Vec<Spring>,
}

impl VRMCSpringBone {
    pub fn all_joints(&self) -> Vec<SpringJoint> {
        self.springs
            .iter()
            .flat_map(|spring| spring.joints.clone())
            .collect()
    }

    pub fn spring_colliders(
        &self,
        collider_group_indices: &[usize],
    ) -> Vec<Collider> {
        collider_group_indices
            .iter()
            .filter_map(|index| self.collider_groups.get(*index))
            .flat_map(|group| group.colliders.clone())
            .flat_map(|index| self.colliders.get(index as usize).cloned())
            .collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct ColliderGroup {
    /// Group name
    pub name: Option<String>,

    /// The list of colliders belonging to this group.
    /// Each value is an index of `VRMCSpringBone::colliders`.
    pub colliders: Vec<u64>,
}

/// Represents the collision detection for spring bone.
/// It consists of the target node index and the collider shape.
#[derive(Serialize, Deserialize, Debug, Copy, Clone)]
pub struct Collider {
    pub node: usize,
    pub shape: ColliderShape,
}

#[derive(Serialize, Deserialize)]
pub struct Spring {
    /// Spring name
    #[serde(default)]
    pub name: String,

    /// The list of joints that make up the springBone.
    pub joints: Vec<SpringJoint>,

    /// Each value is an index of `VRMCSpringBone::colliderGroups`.
    #[serde(rename = "colliderGroups")]
    pub collider_groups: Option<Vec<usize>>,

    pub center: Option<usize>,
}

/// The node of a single glTF with spring bone settings.
#[derive(Serialize, Deserialize, Copy, Clone, Debug)]
pub struct SpringJoint {
    pub node: usize,
    #[serde(rename = "dragForce", default = "default_drag_force")]
    pub drag_force: Option<f32>,
    #[serde(rename = "gravityDir", default = "default_gravity_dir")]
    pub gravity_dir: Option<[f32; 3]>,
    #[serde(rename = "gravityPower", default = "default_gravity_power")]
    pub gravity_power: Option<f32>,
    #[serde(rename = "hitRadius", default = "default_hit_radius")]
    pub hit_radius: Option<f32>,
    #[serde(default = "default_stiffness")]
    pub stiffness: Option<f32>,
    #[serde(default, skip_serializing_if = "SpringJointExtensions::is_empty")]
    pub extensions: SpringJointExtensions,
}

fn default_drag_force() -> Option<f32> {
    Some(0.5)
}

fn default_gravity_dir() -> Option<[f32; 3]> {
    Some([0.0, -1.0, 0.0])
}

fn default_gravity_power() -> Option<f32> {
    Some(0.0)
}

fn default_hit_radius() -> Option<f32> {
    Some(0.0)
}

fn default_stiffness() -> Option<f32> {
    Some(1.0)
}

/// The shape of the collision detection for [Collider]
#[derive(Serialize, Deserialize, Debug, Copy, Clone, PartialEq, Component, Reflect)]
#[reflect(Component, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColliderShape {
    Sphere(Sphere),
    Capsule(Capsule),
}

impl Default for ColliderShape {
    fn default() -> Self {
        Self::Sphere(Sphere::default())
    }
}

impl ColliderShape {
    /// Pushes `next_tail` out of the collider and re-projects it to `bone_length`
    /// from `head_global_pos`.
    ///
    /// `collider` is the world transform of the collider's node, and
    /// `joint_radius` is the joint's `hitRadius`, which widens the collider. A
    /// `next_tail` outside the widened collider is left unchanged. A `next_tail`
    /// exactly at a sphere's center or on a capsule's segment is pushed sideways,
    /// perpendicular to the segment and to the direction of the head.
    pub fn apply_collision(
        &self,
        next_tail: &mut Vec3,
        collider: &GlobalTransform,
        head_global_pos: Vec3,
        joint_radius: f32,
        bone_length: f32,
    ) {
        let (scale, _, _) = collider.to_scale_rotation_translation();
        let max_collider_scale = scale.abs().max_element();
        match self {
            Self::Sphere(sphere) => {
                let center = collider.transform_point(Vec3::from(sphere.offset));
                let r = joint_radius + sphere.radius * max_collider_scale;
                push_out_of_sphere(
                    next_tail,
                    center,
                    Vec3::ZERO,
                    r,
                    head_global_pos,
                    bone_length,
                );
            }
            Self::Capsule(capsule) => {
                let r = joint_radius + capsule.radius * max_collider_scale;
                let start = collider.transform_point(Vec3::from(capsule.offset));
                let end = collider.transform_point(Vec3::from(capsule.tail));
                let closest = closest_point_on_segment(*next_tail, start, end);
                push_out_of_sphere(
                    next_tail,
                    closest,
                    end - start,
                    r,
                    head_global_pos,
                    bone_length,
                );
            }
        }
    }

    #[inline]
    pub const fn radius(&self) -> f32 {
        match self {
            Self::Sphere(sphere) => sphere.radius,
            Self::Capsule(capsule) => capsule.radius,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone, PartialEq, Component, Reflect, Default)]
#[reflect(Component, Serialize, Deserialize)]
#[serde(default)]
pub struct Sphere {
    /// Local coordinate of the sphere center
    pub offset: [f32; 3],
    /// Radius of the sphere
    pub radius: f32,
}

/// 楕円形の
#[derive(Serialize, Deserialize, Debug, Copy, Clone, PartialEq, Component, Reflect, Default)]
#[reflect(Component, Serialize, Deserialize)]
#[serde(default)]
pub struct Capsule {
    /// Local coordinate of the center of the half sphere at the start point of the capsule
    pub offset: [f32; 3],
    /// Radius of the half sphere and cylinder part of the capsule
    pub radius: f32,
    /// Local coordinate of the center of the half sphere at the end point of the capsule
    pub tail: [f32; 3],
}

fn closest_point_on_segment(
    point: Vec3,
    start: Vec3,
    end: Vec3,
) -> Vec3 {
    let segment = end - start;
    let length_squared = segment.length_squared();
    if length_squared == 0.0 {
        return start;
    }
    let t = (point - start).dot(segment) / length_squared;
    start + segment * t.clamp(0.0, 1.0)
}

fn push_out_of_sphere(
    next_tail: &mut Vec3,
    collider_center: Vec3,
    collider_axis: Vec3,
    r: f32,
    head_global_pos: Vec3,
    bone_length: f32,
) {
    let delta = *next_tail - collider_center;
    if delta.length_squared() <= r * r {
        let Some(dir) = delta
            .try_normalize()
            .or_else(|| sideways_direction(collider_center - head_global_pos, collider_axis))
        else {
            return;
        };
        let pos_from_collider = collider_center + dir * r;
        let from_head = (pos_from_collider - head_global_pos)
            .try_normalize()
            .unwrap_or(dir);
        *next_tail = head_global_pos + from_head * bone_length;
    }
}

fn sideways_direction(
    head_to_center: Vec3,
    collider_axis: Vec3,
) -> Option<Vec3> {
    collider_axis
        .cross(head_to_center)
        .try_normalize()
        .or_else(|| {
            head_to_center
                .try_normalize()
                .map(Vec3::any_orthonormal_vector)
        })
        .or_else(|| {
            collider_axis
                .try_normalize()
                .map(Vec3::any_orthonormal_vector)
        })
}

#[cfg(test)]
mod tests {
    use crate::success;
    use crate::tests::TestResult;
    use crate::vrm::gltf::extensions::vrmc_spring_bone::{
        Capsule, ColliderShape, Sphere, VRMCSpringBone,
    };
    use bevy::math::{Quat, Vec3};
    use bevy::prelude::{GlobalTransform, Transform};
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn deserialize_vrmc_spring_bone() -> TestResult {
        let _spring_bone: VRMCSpringBone =
            serde_json::from_str(include_str!("vrmc_spring_bone.json"))?;
        success!()
    }

    #[test]
    fn deserialize_vrmc_spring_bone_without_optional_collections() -> TestResult {
        let spring_bone: VRMCSpringBone = serde_json::from_str(r#"{"specVersion":"1.0"}"#)?;

        assert!(spring_bone.colliders.is_empty());
        assert!(spring_bone.collider_groups.is_empty());
        assert!(spring_bone.springs.is_empty());
        success!()
    }

    #[test]
    fn reject_invalid_vrmc_spring_bone_collections() {
        for invalid in [
            "{}",
            r#"{"specVersion":"1.0","colliders":null}"#,
            r#"{"specVersion":"1.0","colliderGroups":null}"#,
            r#"{"specVersion":"1.0","springs":null}"#,
        ] {
            assert!(serde_json::from_str::<VRMCSpringBone>(invalid).is_err());
        }
    }

    #[test]
    fn spring_joint_takes_the_specification_defaults_for_omitted_properties() -> TestResult {
        let spring_bone: VRMCSpringBone =
            serde_json::from_str(r#"{"specVersion":"1.0","springs":[{"joints":[{"node":3}]}]}"#)?;
        let joint = &spring_bone.springs[0].joints[0];

        assert_eq!(joint.node, 3);
        assert_eq!(joint.drag_force, Some(0.5));
        assert_eq!(joint.gravity_dir, Some([0.0, -1.0, 0.0]));
        assert_eq!(joint.gravity_power, Some(0.0));
        assert_eq!(joint.hit_radius, Some(0.0));
        assert_eq!(joint.stiffness, Some(1.0));

        success!()
    }

    #[test]
    fn spring_joint_keeps_the_values_of_a_partially_specified_joint() -> TestResult {
        let spring_bone: VRMCSpringBone = serde_json::from_str(
            r#"{"specVersion":"1.0","springs":[{"joints":[{"node":3,"stiffness":0.75}]}]}"#,
        )?;
        let joint = &spring_bone.springs[0].joints[0];

        assert_eq!(joint.stiffness, Some(0.75));
        assert_eq!(joint.drag_force, Some(0.5));
        assert_eq!(joint.gravity_dir, Some([0.0, -1.0, 0.0]));
        assert_eq!(joint.gravity_power, Some(0.0));
        assert_eq!(joint.hit_radius, Some(0.0));

        success!()
    }

    #[test]
    fn spring_takes_the_specification_defaults_for_omitted_properties() -> TestResult {
        let spring_bone: VRMCSpringBone =
            serde_json::from_str(r#"{"specVersion":"1.0","springs":[{"joints":[{"node":3}]}]}"#)?;
        let spring = &spring_bone.springs[0];

        assert_eq!(spring.name, "");
        assert!(spring.collider_groups.is_none());
        assert!(spring.center.is_none());

        success!()
    }

    #[test]
    fn collider_shape_takes_the_specification_defaults_for_omitted_properties() -> TestResult {
        let sphere: ColliderShape = serde_json::from_str(r#"{"sphere":{}}"#)?;
        assert_eq!(sphere, ColliderShape::Sphere(Sphere::default()));
        assert_eq!(sphere.radius(), 0.0);

        let capsule: ColliderShape = serde_json::from_str(r#"{"capsule":{}}"#)?;
        assert_eq!(capsule, ColliderShape::Capsule(Capsule::default()));
        assert_eq!(capsule.radius(), 0.0);

        let offset: ColliderShape = serde_json::from_str(r#"{"sphere":{"radius":0.5}}"#)?;
        assert_eq!(
            offset,
            ColliderShape::Sphere(Sphere {
                offset: [0.0; 3],
                radius: 0.5
            })
        );

        success!()
    }

    fn y_axis_capsule(
        half_length: f32,
        radius: f32,
    ) -> ColliderShape {
        ColliderShape::Capsule(Capsule {
            offset: [0.0, -half_length, 0.0],
            radius,
            tail: [0.0, half_length, 0.0],
        })
    }

    fn distance_to_y_axis_segment(
        point: Vec3,
        half_length: f32,
    ) -> f32 {
        point.distance(Vec3::new(
            0.0,
            point.y.clamp(-half_length, half_length),
            0.0,
        ))
    }

    fn tail_toward(
        head: Vec3,
        target: Vec3,
        bone_length: f32,
    ) -> Vec3 {
        head + (target - head).normalize() * bone_length
    }

    fn assert_bone_length(
        tail: Vec3,
        head: Vec3,
        bone_length: f32,
    ) {
        assert!(tail.is_finite(), "tail: {tail:?}");
        assert!(
            (tail.distance(head) - bone_length).abs() < 1e-5,
            "tail {tail:?} is {} from head {head:?}, expected {bone_length}",
            tail.distance(head)
        );
    }

    /// Asserts that a tail inside the side of a capsule is pushed away from the
    /// segment, perpendicular to it, and stays one bone length from the head.
    ///
    /// Case: a skirt strand swings into the capsule collider of a thigh.
    #[test]
    fn a_capsule_pushes_a_tail_inside_its_side_out_perpendicular_to_the_segment() {
        let capsule = y_axis_capsule(1.0, 0.5);
        let head = Vec3::new(0.0, 0.0, 1.0);
        let tail = tail_toward(head, Vec3::new(0.2, 0.0, 0.0), 1.0);
        let mut next_tail = tail;

        capsule.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_bone_length(next_tail, head, 1.0);
        assert!(next_tail.y.abs() < 1e-6, "next_tail: {next_tail:?}");
        assert!(
            distance_to_y_axis_segment(next_tail, 1.0) > distance_to_y_axis_segment(tail, 1.0),
            "next_tail {next_tail:?} is not farther from the segment than {tail:?}"
        );
    }

    /// Asserts that a tail inside the hemisphere at the `tail` end of a capsule is
    /// pushed out through that hemisphere, away from the end point and further
    /// along the axis.
    ///
    /// Case: a hair strand brushes the rounded top of an upper-arm capsule.
    #[test]
    fn a_capsule_pushes_a_tail_beyond_its_tail_end_out_through_the_hemisphere() {
        let capsule = y_axis_capsule(1.0, 0.5);
        let head = Vec3::new(0.0, 1.5, 1.0);
        let tail = tail_toward(head, Vec3::new(0.1, 1.2, 0.0), 1.0);
        let mut next_tail = tail;

        capsule.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_bone_length(next_tail, head, 1.0);
        let end = Vec3::new(0.0, 1.0, 0.0);
        assert!(
            next_tail.distance(end) > tail.distance(end),
            "next_tail {next_tail:?} is not farther from the end than {tail:?}"
        );
        assert!(next_tail.y > tail.y, "next_tail: {next_tail:?}");
    }

    /// Asserts that a tail inside the hemisphere at the `offset` end of a capsule
    /// is pushed out through that hemisphere, away from the end point and further
    /// along the axis.
    ///
    /// Case: a skirt strand brushes the rounded bottom of a thigh capsule.
    #[test]
    fn a_capsule_pushes_a_tail_before_its_offset_end_out_through_the_hemisphere() {
        let capsule = y_axis_capsule(1.0, 0.5);
        let head = Vec3::new(0.0, -1.5, 1.0);
        let tail = tail_toward(head, Vec3::new(0.1, -1.2, 0.0), 1.0);
        let mut next_tail = tail;

        capsule.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_bone_length(next_tail, head, 1.0);
        let start = Vec3::new(0.0, -1.0, 0.0);
        assert!(
            next_tail.distance(start) > tail.distance(start),
            "next_tail {next_tail:?} is not farther from the start than {tail:?}"
        );
        assert!(next_tail.y < tail.y, "next_tail: {next_tail:?}");
    }

    /// Asserts that a tail outside a capsule is left exactly where it is.
    ///
    /// Case: a strand hangs clear of the thigh capsule next to it.
    #[test]
    fn a_capsule_leaves_a_tail_outside_it_unchanged() {
        let capsule = y_axis_capsule(1.0, 0.5);
        let head = Vec3::new(0.0, 0.0, 1.0);
        let tail = tail_toward(head, Vec3::new(0.8, 0.0, 0.0), 1.0);
        let mut next_tail = tail;

        capsule.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_eq!(next_tail, tail);
    }

    /// Asserts that a capsule whose `offset` and `tail` coincide pushes a tail out
    /// exactly as a sphere of the same radius at that point does.
    ///
    /// Case: a model declares a capsule collider with both end points at the
    /// same position.
    #[test]
    fn a_zero_length_capsule_collides_as_a_sphere() {
        let capsule = ColliderShape::Capsule(Capsule {
            offset: [0.0; 3],
            radius: 0.5,
            tail: [0.0; 3],
        });
        let sphere = ColliderShape::Sphere(Sphere {
            offset: [0.0; 3],
            radius: 0.5,
        });
        let head = Vec3::new(0.0, 0.0, 1.0);
        let tail = tail_toward(head, Vec3::new(0.2, 0.0, 0.0), 1.0);
        let mut capsule_tail = tail;
        let mut sphere_tail = tail;

        capsule.apply_collision(
            &mut capsule_tail,
            &GlobalTransform::default(),
            head,
            0.0,
            1.0,
        );
        sphere.apply_collision(
            &mut sphere_tail,
            &GlobalTransform::default(),
            head,
            0.0,
            1.0,
        );

        assert_ne!(capsule_tail, tail);
        assert!(
            capsule_tail.abs_diff_eq(sphere_tail, 1e-6),
            "capsule {capsule_tail:?}, sphere {sphere_tail:?}"
        );
    }

    /// Asserts that a capsule's end points follow the collider's world transform
    /// and its radius scales with the largest axis of the world scale.
    ///
    /// Case: a capsule collider sits on a rotated, translated node whose scale
    /// is not uniform.
    #[test]
    fn a_capsule_follows_the_world_transform_of_its_collider_node() {
        let local = ColliderShape::Capsule(Capsule {
            offset: [-1.0, 0.0, 0.0],
            radius: 0.25,
            tail: [1.0, 0.0, 0.0],
        });
        let node = GlobalTransform::from(Transform {
            translation: Vec3::new(3.0, 0.0, 0.0),
            rotation: Quat::from_rotation_z(FRAC_PI_2),
            scale: Vec3::new(1.0, 2.0, 1.0),
        });
        let world = ColliderShape::Capsule(Capsule {
            offset: [3.0, -1.0, 0.0],
            radius: 0.5,
            tail: [3.0, 1.0, 0.0],
        });
        let head = Vec3::new(3.0, 0.0, 1.0);
        let tail = tail_toward(head, Vec3::new(3.2, 0.0, 0.0), 1.0);
        let mut local_tail = tail;
        let mut world_tail = tail;

        local.apply_collision(&mut local_tail, &node, head, 0.0, 1.0);
        world.apply_collision(&mut world_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_ne!(world_tail, tail);
        assert!(
            local_tail.abs_diff_eq(world_tail, 1e-5),
            "local {local_tail:?}, world {world_tail:?}"
        );
    }

    /// Asserts that the joint's hit radius widens a capsule, so a tail just
    /// outside the capsule is pushed out only when the hit radius reaches it.
    ///
    /// Case: a strand with a thick `hitRadius` hangs just outside a thigh capsule.
    #[test]
    fn a_joint_hit_radius_widens_a_capsule() {
        let capsule = y_axis_capsule(1.0, 0.5);
        let head = Vec3::new(0.0, 0.0, 1.0);
        let tail = tail_toward(head, Vec3::new(0.6, 0.0, 0.0), 1.0);
        let mut thin_tail = tail;
        let mut thick_tail = tail;

        capsule.apply_collision(&mut thin_tail, &GlobalTransform::default(), head, 0.0, 1.0);
        capsule.apply_collision(&mut thick_tail, &GlobalTransform::default(), head, 0.1, 1.0);

        assert_eq!(thin_tail, tail);
        assert_bone_length(thick_tail, head, 1.0);
        assert!(
            distance_to_y_axis_segment(thick_tail, 1.0) > distance_to_y_axis_segment(tail, 1.0),
            "thick_tail {thick_tail:?} is not farther from the segment than {tail:?}"
        );
    }

    /// Asserts that a tail exactly on a capsule's segment is pushed sideways out
    /// of the capsule rather than left on the segment.
    ///
    /// Case: a strand's tail lands exactly on the axis of a thigh capsule while
    /// its head hangs beside the thigh.
    #[test]
    fn a_tail_on_the_capsule_segment_is_pushed_sideways_out_of_it() {
        let capsule = y_axis_capsule(1.0, 0.25);
        let head = Vec3::new(1.0, 0.0, 0.0);
        let mut next_tail = Vec3::ZERO;

        capsule.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_bone_length(next_tail, head, 1.0);
        assert!(next_tail.y.abs() < 1e-6, "next_tail: {next_tail:?}");
        assert!(
            distance_to_y_axis_segment(next_tail, 1.0) > 0.9 * 0.25,
            "next_tail: {next_tail:?}"
        );
    }

    /// Asserts that a tail exactly on a capsule's end point, in line with the
    /// segment and the head, is pushed sideways out of the capsule.
    ///
    /// Case: a strand hangs straight down from a joint directly above the top
    /// end of a vertical capsule, and its tail lands on that end point.
    #[test]
    fn a_tail_on_a_capsule_end_in_line_with_the_head_is_pushed_sideways_out_of_it() {
        let capsule = y_axis_capsule(1.0, 0.25);
        let head = Vec3::new(0.0, 2.0, 0.0);
        let mut next_tail = Vec3::new(0.0, 1.0, 0.0);

        capsule.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_bone_length(next_tail, head, 1.0);
        assert!(
            distance_to_y_axis_segment(next_tail, 1.0) > 0.9 * 0.25,
            "next_tail: {next_tail:?}"
        );
    }

    /// Asserts that a tail exactly at a sphere's center is pushed sideways out of
    /// the sphere rather than left at the center.
    ///
    /// Case: a strand's tail lands exactly on the center of a head sphere
    /// collider.
    #[test]
    fn a_tail_at_the_sphere_center_is_pushed_sideways_out_of_it() {
        let sphere = ColliderShape::Sphere(Sphere {
            offset: [0.0; 3],
            radius: 0.25,
        });
        let head = Vec3::new(1.0, 0.0, 0.0);
        let mut next_tail = Vec3::ZERO;

        sphere.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 1.0);

        assert_bone_length(next_tail, head, 1.0);
        assert!(next_tail.length() > 0.9 * 0.25, "next_tail: {next_tail:?}");
    }

    /// Asserts that a push-out point landing exactly on the head leaves the tail
    /// one bone length from the head along the collider's outward normal.
    ///
    /// Case: a joint sits exactly on the surface of a sphere collider and its
    /// tail points straight into the sphere.
    #[test]
    fn a_push_out_point_on_the_head_keeps_the_bone_length() {
        let sphere = ColliderShape::Sphere(Sphere {
            offset: [0.0; 3],
            radius: 0.5,
        });
        let head = Vec3::new(0.5, 0.0, 0.0);
        let mut next_tail = Vec3::new(0.25, 0.0, 0.0);

        sphere.apply_collision(&mut next_tail, &GlobalTransform::default(), head, 0.0, 0.25);

        assert!(
            next_tail.abs_diff_eq(Vec3::new(0.75, 0.0, 0.0), 1e-6),
            "next_tail: {next_tail:?}"
        );
    }

    /// Asserts that a push-out point a fraction of a millimetre from the head is
    /// still re-projected to one bone length from the head.
    ///
    /// Case: a joint sits a tenth of a millimetre outside a sphere collider and
    /// its tail points straight into the sphere.
    #[test]
    fn a_push_out_point_next_to_the_head_keeps_the_bone_length() {
        let sphere = ColliderShape::Sphere(Sphere {
            offset: [0.0; 3],
            radius: 0.5,
        });
        let head = Vec3::new(0.5001, 0.0, 0.0);
        let mut next_tail = Vec3::new(0.25, 0.0, 0.0);

        sphere.apply_collision(
            &mut next_tail,
            &GlobalTransform::default(),
            head,
            0.0,
            0.2501,
        );

        assert_bone_length(next_tail, head, 0.2501);
    }
}
