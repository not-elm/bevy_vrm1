//! This module defines the data structures for VRMA extensions in the GLTF format.

use crate::error::AppResult;
use crate::vrm::gltf::extensions::{VrmNode, obtain_extensions, obtain_vrmc_vrm};
use bevy::gltf::Gltf;
use bevy::platform::collections::HashMap;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub(crate) struct VrmaExpressions {
    /// The preset expressions, or an empty map when the file omits `preset`,
    /// which `VRMC_vrm_animation-1.0` marks optional.
    #[serde(default)]
    pub preset: HashMap<String, VrmNode>,
}

#[derive(Serialize, Deserialize, Debug)]
pub(crate) struct VrmaHumanoid {
    #[serde(rename = "humanBones")]
    pub human_bones: HashMap<String, VrmNode>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct VRMCVrmAnimation {
    pub expressions: Option<VrmaExpressions>,
    /// The source rig's humanoid bones, or `None` when the file omits
    /// `humanoid`, which `VRMC_vrm_animation-1.0` marks optional.
    pub humanoid: Option<VrmaHumanoid>,
    #[serde(rename = "specVersion")]
    pub spec_version: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct VrmaExtensions {
    #[serde(rename = "VRMC_vrm_animation")]
    pub vrmc_vrm_animation: VRMCVrmAnimation,
}

impl VrmaExtensions {
    pub fn new(json: &serde_json::map::Map<String, serde_json::Value>) -> AppResult<Self> {
        Ok(Self {
            vrmc_vrm_animation: serde_json::from_value(obtain_vrmc_vrm(json)?)?,
        })
    }

    pub fn from_gltf(gltf: &Gltf) -> AppResult<Self> {
        Self::new(obtain_extensions(gltf)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::success;
    use crate::tests::TestResult;

    /// Asserts that an extension holding only `specVersion` parses, with no
    /// humanoid and no expressions.
    ///
    /// Case: an exporter writes the minimal `VRMC_vrm_animation` object that
    /// the specification allows.
    #[test]
    fn deserialize_vrma_animation_with_only_a_spec_version() -> TestResult {
        let extensions: VrmaExtensions = serde_json::from_value(serde_json::json!({
            "VRMC_vrm_animation": { "specVersion": "1.0" }
        }))?;

        assert!(extensions.vrmc_vrm_animation.humanoid.is_none());
        assert!(extensions.vrmc_vrm_animation.expressions.is_none());
        success!()
    }

    /// Asserts that a VRMA whose only animated part is `lookAt` parses
    /// without a humanoid.
    ///
    /// Case: an app loads a gaze-only `.vrma` that animates the lookAt node
    /// and defines no humanoid bones.
    #[test]
    fn deserialize_a_look_at_only_vrma_animation_without_humanoid() -> TestResult {
        let extensions: VrmaExtensions = serde_json::from_value(serde_json::json!({
            "VRMC_vrm_animation": {
                "specVersion": "1.0",
                "lookAt": { "node": 0, "offsetFromHeadBone": [0.0, 0.06, 0.0] }
            }
        }))?;

        assert!(extensions.vrmc_vrm_animation.humanoid.is_none());
        success!()
    }

    /// Asserts that a present `humanoid` still parses into its bone map.
    ///
    /// Case: an app loads an ordinary body-motion `.vrma` that maps the hips
    /// to a glTF node.
    #[test]
    fn deserialize_a_vrma_animation_with_humanoid_bones() -> TestResult {
        let extensions: VrmaExtensions = serde_json::from_value(serde_json::json!({
            "VRMC_vrm_animation": {
                "specVersion": "1.0",
                "humanoid": { "humanBones": { "hips": { "node": 3 } } }
            }
        }))?;

        let humanoid = extensions
            .vrmc_vrm_animation
            .humanoid
            .expect("the humanoid is present");
        assert_eq!(
            humanoid.human_bones.get("hips").map(|bone| bone.node),
            Some(3)
        );
        success!()
    }

    /// Asserts that an `expressions` object without `preset` parses into an
    /// empty preset map rather than rejecting the file.
    ///
    /// Case: an exporter writes `"expressions": {}`, or animates only custom
    /// expressions and leaves `preset` out.
    #[test]
    fn deserialize_expressions_without_a_preset() -> TestResult {
        for expressions in [
            serde_json::json!({}),
            serde_json::json!({ "custom": { "smirk": { "node": 1 } } }),
        ] {
            let extensions: VrmaExtensions = serde_json::from_value(serde_json::json!({
                "VRMC_vrm_animation": { "specVersion": "1.0", "expressions": expressions }
            }))?;

            let expressions = extensions
                .vrmc_vrm_animation
                .expressions
                .expect("the expressions object is present");
            assert!(expressions.preset.is_empty());
        }
        success!()
    }
}
