use crate::system_set::VrmSystemSets;
use crate::vrm::gltf::extensions::vrmc_spring_bone::{ColliderShape, SpringBoneLimit};
use crate::vrm::spring_bone::limit::{WorldSpringLimit, rotation_arc};
use crate::vrm::spring_bone::{SpringJointProps, SpringJointState, SpringRoot};
use bevy::app::App;
use bevy::math::{Mat4, Vec3};
use bevy::prelude::*;
use bevy::time::Time;

pub struct SpringBoneUpdatePlugin;

impl Plugin for SpringBoneUpdatePlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_systems(
            PostUpdate,
            update_spring_bones
                .in_set(VrmSystemSets::SpringBone)
                .after(VrmSystemSets::PropagateAfterExpressions),
        );
    }
}

fn update_spring_bones(
    mut transforms: Query<(&mut Transform, &mut GlobalTransform)>,
    mut joints: Query<(
        &ChildOf,
        &mut SpringJointState,
        &SpringJointProps,
        Option<&SpringBoneLimit>,
    )>,
    spring_roots: Query<&SpringRoot>,
    time: Res<Time>,
) {
    let delta_time = time.delta_secs();
    for spring_root in spring_roots.iter() {
        let center_gtf = spring_root
            .center_node
            .and_then(|center| transforms.get(center).ok())
            .map(|(_, gtf)| gtf)
            .copied();
        for (index, joint) in spring_root.joints.iter().copied().enumerate() {
            let Ok((child_of, mut state, props, limit)) = joints.get_mut(joint) else {
                continue;
            };
            if state.is_added()
                && let Some((_, tail_gtf)) = spring_root
                    .joints
                    .get(index + 1)
                    .and_then(|tail| transforms.get(*tail).ok())
            {
                state.seed_tail(global_to_center_local(tail_gtf.translation(), &center_gtf));
            }
            let parent_gtf = transforms
                .get(child_of.parent())
                .map(|(_, gtf)| *gtf)
                .unwrap_or_default();
            let parent_global_rotation = parent_gtf.to_scale_rotation_translation().1;
            let Ok((tf, _)) = transforms.get(joint) else {
                continue;
            };
            // An earlier joint in this chain may have just moved the parent.
            let head_global_pos = parent_gtf.transform_point(tf.translation);
            let local_bone = tf.scale * state.bone_axis * state.bone_length;
            let bone_length = parent_gtf
                .affine()
                .transform_vector3(tf.rotation * local_bone)
                .length();

            let current_tail = center_local_to_global(state.current_tail, &center_gtf);
            let prev_tail = center_local_to_global(state.prev_tail, &center_gtf);
            let inertia = (current_tail - prev_tail) * (1. - props.drag_force);
            let rest_rotation = parent_global_rotation * state.initial_local_rotation;
            let stiffness = delta_time * (rest_rotation * state.bone_axis * props.stiffness);
            let external = delta_time * props.gravity_dir * props.gravity_power;

            let next_tail = current_tail + inertia + stiffness + external;
            let limit = limit.map(|limit| limit.in_world(rest_rotation, state.bone_axis));
            let direction = next_tail - head_global_pos;
            let direction = match &limit {
                Some(limit) => limit.constrain(direction),
                None => direction.normalize(),
            };
            let mut next_tail = head_global_pos + direction * bone_length;

            apply_collision(
                &mut next_tail,
                spring_root.colliders.iter().copied(),
                props.hit_radius,
                head_global_pos,
                bone_length,
                limit.as_ref(),
                &transforms,
            );

            state.prev_tail = state.current_tail;
            state.current_tail = global_to_center_local(next_tail, &center_gtf);

            let Ok((mut tf, mut gtf)) = transforms.get_mut(joint) else {
                continue;
            };

            let delta_rotation = if limit.is_some() {
                // Map the constrained direction into the live head's rest
                // rotation frame. The head scale acts on the bone axis before
                // the rotation, so remove the parent scale from the target only.
                let from = tf.scale * state.bone_axis;
                let to = state.initial_local_rotation.conjugate()
                    * parent_gtf
                        .affine()
                        .inverse()
                        .transform_vector3(next_tail - head_global_pos);
                match (from.try_normalize(), to.try_normalize()) {
                    (Some(from), Some(to)) => {
                        rotation_arc(from, to, || from.any_orthonormal_vector())
                    }
                    _ => Quat::IDENTITY,
                }
            } else {
                let initial_global_matrix = parent_gtf.to_matrix() * state.initial_local_matrix;
                tail_rotation_or_identity(state.bone_axis, initial_global_matrix, next_tail)
            };
            tf.rotation = state.initial_local_rotation * delta_rotation;
            *gtf = parent_gtf.mul_transform(*tf);
        }
    }
}

fn tail_rotation_or_identity(
    from: Vec3,
    initial_global_matrix: Mat4,
    tail_global_pos: Vec3,
) -> Quat {
    let inverse = initial_global_matrix.inverse();
    let to = inverse.transform_point3(tail_global_pos);
    if let Some(to) = to.try_normalize() {
        Quat::from_rotation_arc(from, to)
    } else {
        let initial_head_global_pos = initial_global_matrix.transform_point3(Vec3::ZERO);
        let to = inverse.transform_vector3(tail_global_pos - initial_head_global_pos);
        rotation_arc_or_identity(from, to)
    }
}

fn rotation_arc_or_identity(
    from: Vec3,
    to: Vec3,
) -> Quat {
    to.try_normalize()
        .map(|to| Quat::from_rotation_arc(from, to))
        .unwrap_or(Quat::IDENTITY)
}

fn center_local_to_global(
    tail_pos: Vec3,
    center_gtf: &Option<GlobalTransform>,
) -> Vec3 {
    if let Some(gtf) = center_gtf.as_ref() {
        gtf.transform_point(tail_pos)
    } else {
        tail_pos
    }
}

fn global_to_center_local(
    tail_pos: Vec3,
    center_gtf: &Option<GlobalTransform>,
) -> Vec3 {
    if let Some(gtf) = center_gtf.as_ref() {
        gtf.to_matrix().inverse().transform_point3(tail_pos)
    } else {
        tail_pos
    }
}

fn apply_collision(
    next_tail: &mut Vec3,
    collider_entities: impl Iterator<Item = (Entity, ColliderShape)>,
    joint_radius: f32,
    head_global_pos: Vec3,
    bone_length: f32,
    limit: Option<&WorldSpringLimit>,
    transforms: &Query<(&mut Transform, &mut GlobalTransform)>,
) {
    for (collider, collider_shape) in collider_entities {
        let Ok((_, collider_gtf)) = transforms.get(collider) else {
            continue;
        };
        let previous_tail = *next_tail;
        collider_shape.apply_collision(
            next_tail,
            collider_gtf,
            head_global_pos,
            joint_radius,
            bone_length,
        );
        if let Some(limit) = limit
            && *next_tail != previous_tail
        {
            *next_tail =
                head_global_pos + limit.constrain(*next_tail - head_global_pos) * bone_length;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::test_app;
    use crate::vrm::gltf::extensions::vrmc_spring_bone::{Capsule, Sphere};
    use crate::vrm::spring_bone::{SpringCenterNode, SpringColliders, SpringJoints};

    /// The load-time rest pose knows nothing about where the application put the
    /// avatar, so the tails are seeded from the live pose: a strand at rest stays
    /// at rest on the first frame of an avatar placed away from the origin.
    #[test]
    fn a_strand_at_rest_stays_at_rest_on_a_placed_avatar() {
        for with_center in [false, true] {
            let mut app = test_app();
            app.add_plugins(SpringBoneUpdatePlugin);
            let world = app.world_mut();
            let root = world
                .spawn((
                    Transform::default(),
                    GlobalTransform::from_xyz(0.0, 0.0, 1.0),
                ))
                .id();
            let head = world
                .spawn((
                    Transform::from_xyz(0.0, 1.0, 0.0),
                    GlobalTransform::from_xyz(0.0, 1.0, 1.0),
                    ChildOf(root),
                ))
                .id();
            let tail = world
                .spawn((
                    Transform::from_xyz(0.0, -0.1, 0.0),
                    GlobalTransform::from_xyz(0.0, 0.9, 1.0),
                    ChildOf(head),
                ))
                .id();
            let props = SpringJointProps {
                drag_force: 0.5,
                gravity_dir: Vec3::NEG_Y,
                gravity_power: 0.0,
                hit_radius: 0.0,
                stiffness: 1.0,
            };
            world.entity_mut(head).insert((
                props,
                SpringJointState::from_rest(Vec3::NEG_Y, 0.1, Transform::from_xyz(0.0, 1.0, 0.0)),
                SpringRoot {
                    joints: SpringJoints(vec![head, tail]),
                    colliders: SpringColliders::default(),
                    center_node: SpringCenterNode(with_center.then_some(root)),
                },
            ));
            world.entity_mut(tail).insert(props);

            app.update();

            let rotation = app.world().get::<Transform>(head).unwrap().rotation;
            assert!(
                rotation.angle_between(Quat::IDENTITY) < 1e-3,
                "with_center: {with_center}, rotation: {rotation}"
            );
        }
    }

    #[test]
    fn tail_rotation_matches_previous_behavior_for_finite_direction() {
        let from = Vec3::new(1.0, 2.0, 3.0).normalize();
        let matrix = Mat4::from_scale_rotation_translation(
            Vec3::new(0.75, 1.25, 0.5),
            Quat::from_euler(EulerRot::XYZ, 0.2, -0.3, 0.4),
            Vec3::new(-1.0, 2.0, 3.0),
        );
        let tail = matrix.transform_point3(Vec3::new(-4.0, 5.0, 6.0));

        let actual = tail_rotation_or_identity(from, matrix, tail);
        let previous =
            Quat::from_rotation_arc(from, matrix.inverse().transform_point3(tail).normalize());

        assert_eq!(actual, previous);
    }

    #[test]
    fn tail_rotation_falls_back_when_point_transform_cancels_out() {
        let matrix = Mat4::from_cols_array(&[
            0.35692674,
            -0.6559648,
            -0.06937952,
            0.0,
            1.0731882,
            0.60601205,
            -0.20860665,
            0.0,
            0.0954045,
            3.7252903e-9,
            0.49081358,
            0.0,
            -0.09683231,
            1.3288133,
            0.070472986,
            1.0,
        ]);
        let head = matrix.transform_point3(Vec3::ZERO);
        let tail = Vec3::new(-0.0968323, 1.3288133, 0.070473);
        let inverse = matrix.inverse();
        let via_point = inverse.transform_point3(tail);
        let via_vector = inverse.transform_vector3(tail - head);

        let actual = tail_rotation_or_identity(Vec3::Y, matrix, tail);
        let expected = Quat::from_rotation_arc(Vec3::Y, via_vector.normalize());

        assert_eq!(via_point, Vec3::ZERO);
        assert_ne!(via_vector, Vec3::ZERO);
        assert!(actual.is_finite());
        assert_eq!(actual, expected);
    }

    #[test]
    fn rotation_arc_is_identity_for_zero_direction() {
        assert_eq!(
            rotation_arc_or_identity(Vec3::Y, Vec3::ZERO),
            Quat::IDENTITY
        );
        assert_eq!(
            tail_rotation_or_identity(Vec3::Y, Mat4::IDENTITY, Vec3::ZERO),
            Quat::IDENTITY
        );
    }

    const STRAND_HEAD: Vec3 = Vec3::new(0.0, 1.0, 0.0);

    const STRAND_BONE_LENGTH: f32 = 0.1;

    /// A one-joint strand whose head sits at [`STRAND_HEAD`] and whose tail
    /// hangs [`STRAND_BONE_LENGTH`] straight down. Its joint has full drag, no
    /// stiffness and no gravity, so the tail moves only when a collider pushes it.
    ///
    /// Transforms are not propagated, so each collider keeps the world position
    /// it is spawned or moved to.
    struct Strand {
        app: App,
        head: Entity,
        colliders: Vec<Entity>,
    }

    impl Strand {
        fn spawn(colliders: &[(Vec3, ColliderShape)]) -> Self {
            let mut app = test_app();
            app.add_plugins(SpringBoneUpdatePlugin);
            let world = app.world_mut();
            let root = world
                .spawn((Transform::default(), GlobalTransform::default()))
                .id();
            let head = world
                .spawn((
                    Transform::from_translation(STRAND_HEAD),
                    GlobalTransform::from_translation(STRAND_HEAD),
                    ChildOf(root),
                ))
                .id();
            let tail = world
                .spawn((
                    Transform::from_xyz(0.0, -STRAND_BONE_LENGTH, 0.0),
                    GlobalTransform::from_translation(STRAND_HEAD - Vec3::Y * STRAND_BONE_LENGTH),
                    ChildOf(head),
                ))
                .id();
            let props = SpringJointProps {
                drag_force: 1.0,
                gravity_dir: Vec3::NEG_Y,
                gravity_power: 0.0,
                hit_radius: 0.0,
                stiffness: 0.0,
            };
            let colliders: Vec<(Entity, ColliderShape)> = colliders
                .iter()
                .map(|&(translation, shape)| {
                    let collider = world
                        .spawn((
                            Transform::from_translation(translation),
                            GlobalTransform::from_translation(translation),
                            shape,
                        ))
                        .id();
                    (collider, shape)
                })
                .collect();
            world.entity_mut(head).insert((
                props,
                SpringJointState::from_rest(
                    Vec3::NEG_Y,
                    STRAND_BONE_LENGTH,
                    Transform::from_translation(STRAND_HEAD),
                ),
                SpringRoot {
                    joints: SpringJoints(vec![head, tail]),
                    colliders: SpringColliders(colliders.clone()),
                    center_node: SpringCenterNode(None),
                },
            ));
            world.entity_mut(tail).insert(props);
            Self {
                app,
                head,
                colliders: colliders.into_iter().map(|(entity, _)| entity).collect(),
            }
        }

        fn move_collider(
            &mut self,
            index: usize,
            translation: Vec3,
        ) {
            self.app
                .world_mut()
                .entity_mut(self.colliders[index])
                .insert((
                    Transform::from_translation(translation),
                    GlobalTransform::from_translation(translation),
                ));
        }

        fn tail(&self) -> Vec3 {
            self.app
                .world()
                .get::<SpringJointState>(self.head)
                .expect("the head joint carries its spring state")
                .current_tail
        }

        fn assert_tail_keeps_the_bone_length(&self) {
            let tail = self.tail();
            assert!(tail.is_finite(), "tail: {tail:?}");
            assert!(
                (tail.distance(STRAND_HEAD) - STRAND_BONE_LENGTH).abs() < 1e-5,
                "tail {tail:?} is {} from the head",
                tail.distance(STRAND_HEAD)
            );
        }
    }

    fn z_axis_capsule() -> ColliderShape {
        ColliderShape::Capsule(Capsule {
            offset: [0.0, 0.0, -0.05],
            radius: 0.05,
            tail: [0.0, 0.0, 0.05],
        })
    }

    /// Asserts that a capsule collider leaves a strand alone while it is far
    /// away, and pushes the tail out of itself once its node moves into the
    /// strand's path.
    ///
    /// Case: an animated arm carries its capsule collider from a distance into
    /// a hanging hair strand.
    #[test]
    fn a_strand_is_pushed_out_of_a_capsule_collider_moved_into_its_path() {
        let capsule_center = Vec3::new(0.03, 0.9, 0.0);
        let mut strand = Strand::spawn(&[(Vec3::new(1.0, 0.9, 0.0), z_axis_capsule())]);

        strand.app.update();
        strand.app.update();
        assert!(
            strand
                .tail()
                .abs_diff_eq(STRAND_HEAD - Vec3::Y * STRAND_BONE_LENGTH, 1e-6),
            "a distant capsule moved the tail to {:?}",
            strand.tail()
        );

        strand.move_collider(0, capsule_center);
        strand.app.update();

        let tail = strand.tail();
        strand.assert_tail_keeps_the_bone_length();
        assert!(tail.x < 0.0, "tail: {tail:?}");
        assert!(
            (tail - capsule_center).truncate().length() > 0.9 * 0.05,
            "the tail {tail:?} is still inside the capsule"
        );
    }

    /// Asserts that every collider of a strand pushes its tail, not only the
    /// first one in the list.
    ///
    /// Case: a strand's collider group holds one capsule on each thigh, and only
    /// the second capsule reaches the strand.
    #[test]
    fn every_collider_of_a_strand_pushes_its_tail() {
        let capsule_center = Vec3::new(0.03, 0.9, 0.0);
        let mut strand = Strand::spawn(&[
            (Vec3::new(1.0, 0.9, 0.0), z_axis_capsule()),
            (capsule_center, z_axis_capsule()),
        ]);

        strand.app.update();

        let tail = strand.tail();
        strand.assert_tail_keeps_the_bone_length();
        assert!(
            (tail - capsule_center).truncate().length() > 0.9 * 0.05,
            "the tail {tail:?} is still inside the second capsule"
        );
    }

    /// Asserts that a strand stays finite and keeps its bone length on the
    /// frames after a collider pushes its tail onto the head.
    ///
    /// Case: a sphere collider's surface passes exactly through a joint that has
    /// no inertia, stiffness or gravity to move its tail on the next frame.
    #[test]
    fn a_strand_stays_finite_after_a_collider_pushes_its_tail_onto_the_head() {
        let sphere = ColliderShape::Sphere(Sphere {
            offset: [0.0; 3],
            radius: 0.2,
        });
        let mut strand = Strand::spawn(&[(Vec3::new(0.0, 0.8, 0.0), sphere)]);

        for _ in 0..3 {
            strand.app.update();
        }

        strand.assert_tail_keeps_the_bone_length();
        let rotation = strand
            .app
            .world()
            .get::<Transform>(strand.head)
            .expect("the head joint keeps its transform")
            .rotation;
        assert!(rotation.is_finite(), "rotation: {rotation:?}");
    }
}
