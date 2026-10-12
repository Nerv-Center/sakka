use crate::{BlenderParams, JobKind, VideoParams};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const ENCODING_METADATA_KEY: &str = "_encoding";

const RECIPE_VERSION: u32 = 1;
const METADATA_VERSION: u32 = 1;
const IMAGE_QUALITY_MIN: u8 = 1;
const IMAGE_QUALITY_MAX: u8 = 100;
const FIXED_QUALITY: u8 = 80;
const VIDEO_CRF_MIN: u8 = 0;
const VIDEO_CRF_MAX: u8 = 51;
const VIDEO_MAX_HEIGHT: u32 = 8192;
const BLENDER_MAX_FRAME: i64 = 1_000_000;
const BATCH_MAX_FILES: usize = 25;
const BLENDER_ENGINES: &[&str] = &[
    "CYCLES",
    "BLENDER_EEVEE",
    "BLENDER_EEVEE_NEXT",
    "BLENDER_WORKBENCH",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EncodingRecipe {
    pub version: u32,
    pub kind: JobKind,
    pub quality: u8,
    pub video: Option<VideoParams>,
    pub blender: Option<BlenderParams>,
}

impl EncodingRecipe {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != RECIPE_VERSION {
            return Err(format!(
                "unsupported encoding recipe version {}",
                self.version
            ));
        }

        match self.kind {
            JobKind::Avif => {
                self.validate_image_fields()?;
                if !(IMAGE_QUALITY_MIN..=IMAGE_QUALITY_MAX).contains(&self.quality) {
                    return Err(format!(
                        "AVIF quality must be between {IMAGE_QUALITY_MIN} and {IMAGE_QUALITY_MAX}"
                    ));
                }
            }
            JobKind::Jxl => {
                self.validate_image_fields()?;
                self.validate_fixed_quality("JXL")?;
            }
            JobKind::Video => {
                self.validate_fixed_quality("video")?;
                if self.blender.is_some() {
                    return Err("video recipes cannot contain Blender parameters".into());
                }
                let video = self
                    .video
                    .as_ref()
                    .ok_or_else(|| "video recipes require video parameters".to_string())?;
                if !(VIDEO_CRF_MIN..=VIDEO_CRF_MAX).contains(&video.crf) {
                    return Err(format!(
                        "video CRF must be between {VIDEO_CRF_MIN} and {VIDEO_CRF_MAX}"
                    ));
                }
                if video.max_height != 0 && !(2..=VIDEO_MAX_HEIGHT).contains(&video.max_height) {
                    return Err(format!(
                        "video max height must be 0 or between 2 and {VIDEO_MAX_HEIGHT}"
                    ));
                }
                if !video.normalize || !video.optimize {
                    return Err("video recipes must enable normalization and optimization".into());
                }
            }
            JobKind::Blender => {
                self.validate_fixed_quality("Blender")?;
                if self.video.is_some() {
                    return Err("Blender recipes cannot contain video parameters".into());
                }
                let blender = self
                    .blender
                    .as_ref()
                    .ok_or_else(|| "Blender recipes require Blender parameters".to_string())?;
                if !(0..=BLENDER_MAX_FRAME).contains(&blender.frame) {
                    return Err(format!(
                        "Blender frame must be between 0 and {BLENDER_MAX_FRAME}"
                    ));
                }
                if !matches!(blender.format.as_str(), "png" | "jpeg") {
                    return Err("Blender format must be png or jpeg".into());
                }
                if let Some(engine) = blender.engine.as_deref() {
                    if !BLENDER_ENGINES.contains(&engine) {
                        return Err(format!(
                            "Blender engine must be one of {}",
                            BLENDER_ENGINES.join(", ")
                        ));
                    }
                }
            }
        }

        Ok(())
    }

    pub fn job_params(&self) -> serde_json::Value {
        match self.kind {
            JobKind::Avif | JobKind::Jxl => serde_json::json!({}),
            JobKind::Video => self
                .video
                .map(|params| serde_json::to_value(params).expect("VideoParams must serialize"))
                .unwrap_or_else(|| serde_json::json!({})),
            JobKind::Blender => self
                .blender
                .as_ref()
                .map(|params| serde_json::to_value(params).expect("BlenderParams must serialize"))
                .unwrap_or_else(|| serde_json::json!({})),
        }
    }

    pub fn builtin_templates() -> Vec<EncodingTemplate> {
        vec![
            EncodingTemplate {
                id: "avif".into(),
                name: "AVIF".into(),
                recipe: Self {
                    version: RECIPE_VERSION,
                    kind: JobKind::Avif,
                    quality: FIXED_QUALITY,
                    video: None,
                    blender: None,
                },
            },
            EncodingTemplate {
                id: "jxl".into(),
                name: "JPEG XL".into(),
                recipe: Self {
                    version: RECIPE_VERSION,
                    kind: JobKind::Jxl,
                    quality: FIXED_QUALITY,
                    video: None,
                    blender: None,
                },
            },
            EncodingTemplate {
                id: "video-web".into(),
                name: "Web video".into(),
                recipe: Self {
                    version: RECIPE_VERSION,
                    kind: JobKind::Video,
                    quality: FIXED_QUALITY,
                    video: Some(VideoParams {
                        normalize: true,
                        optimize: true,
                        crf: 23,
                        av1: false,
                        max_height: 0,
                    }),
                    blender: None,
                },
            },
            EncodingTemplate {
                id: "video-mobile".into(),
                name: "Mobile video".into(),
                recipe: Self {
                    version: RECIPE_VERSION,
                    kind: JobKind::Video,
                    quality: FIXED_QUALITY,
                    video: Some(VideoParams {
                        normalize: true,
                        optimize: true,
                        crf: 28,
                        av1: false,
                        max_height: 720,
                    }),
                    blender: None,
                },
            },
            EncodingTemplate {
                id: "blender".into(),
                name: "Blender still".into(),
                recipe: Self {
                    version: RECIPE_VERSION,
                    kind: JobKind::Blender,
                    quality: FIXED_QUALITY,
                    video: None,
                    blender: Some(BlenderParams {
                        frame: 1,
                        format: "png".into(),
                        engine: None,
                    }),
                },
            },
        ]
    }

    fn validate_image_fields(&self) -> Result<(), String> {
        if self.video.is_some() || self.blender.is_some() {
            return Err("image recipes cannot contain video or Blender parameters".into());
        }
        Ok(())
    }

    fn validate_fixed_quality(&self, kind: &str) -> Result<(), String> {
        if self.quality != FIXED_QUALITY {
            return Err(format!("{kind} quality must be {FIXED_QUALITY}"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EncodingTemplate {
    pub id: String,
    pub name: String,
    pub recipe: EncodingRecipe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EncodingLimits {
    pub image_quality_min: u8,
    pub image_quality_max: u8,
    pub video_crf_min: u8,
    pub video_crf_max: u8,
    pub video_max_height: u32,
    pub blender_max_frame: i64,
    pub batch_max_files: usize,
}

impl Default for EncodingLimits {
    fn default() -> Self {
        Self {
            image_quality_min: IMAGE_QUALITY_MIN,
            image_quality_max: IMAGE_QUALITY_MAX,
            video_crf_min: VIDEO_CRF_MIN,
            video_crf_max: VIDEO_CRF_MAX,
            video_max_height: VIDEO_MAX_HEIGHT,
            blender_max_frame: BLENDER_MAX_FRAME,
            batch_max_files: BATCH_MAX_FILES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EncodingPresetRef {
    pub id: i64,
    pub revision: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EncodingMetadata {
    pub version: u32,
    pub variant_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_sha256: Option<String>,
    pub preset: Option<EncodingPresetRef>,
}

impl EncodingMetadata {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != METADATA_VERSION {
            return Err(format!(
                "unsupported encoding metadata version {}",
                self.version
            ));
        }
        if !is_lower_hex(&self.variant_id, 32) {
            return Err("variant_id must be exactly 32 lowercase hexadecimal characters".into());
        }
        if let Some(source_sha256) = &self.source_sha256 {
            if !is_lower_hex(source_sha256, 64) {
                return Err(
                    "source_sha256 must be exactly 64 lowercase hexadecimal characters".into(),
                );
            }
        }
        if let Some(preset) = &self.preset {
            if preset.id <= 0 || preset.revision <= 0 {
                return Err("preset id and revision must be positive".into());
            }
        }
        Ok(())
    }
}

fn is_lower_hex(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video_recipe() -> EncodingRecipe {
        EncodingRecipe {
            version: 1,
            kind: JobKind::Video,
            quality: 80,
            video: Some(VideoParams {
                normalize: true,
                optimize: true,
                crf: 23,
                av1: false,
                max_height: 0,
            }),
            blender: None,
        }
    }

    #[test]
    fn validation_rejects_unknown_recipe_version() {
        let mut recipe = video_recipe();
        recipe.version = 2;
        assert!(recipe.validate().is_err());
    }

    #[test]
    fn validation_rejects_params_for_the_wrong_kind() {
        let mut image = EncodingRecipe {
            version: 1,
            kind: JobKind::Avif,
            quality: 80,
            video: None,
            blender: None,
        };
        image.video = video_recipe().video;
        assert!(image.validate().is_err());

        let mut video = video_recipe();
        video.video = None;
        assert!(video.validate().is_err());
    }

    #[test]
    fn validation_rejects_out_of_range_and_nonfunctional_values() {
        let mut avif = EncodingRecipe {
            version: 1,
            kind: JobKind::Avif,
            quality: 0,
            video: None,
            blender: None,
        };
        assert!(avif.validate().is_err());
        avif.quality = 101;
        assert!(avif.validate().is_err());

        let mut video = video_recipe();
        video.video.as_mut().unwrap().crf = 52;
        assert!(video.validate().is_err());
        video.video.as_mut().unwrap().crf = 23;
        video.video.as_mut().unwrap().max_height = 1;
        assert!(video.validate().is_err());
        video.video.as_mut().unwrap().max_height = 8193;
        assert!(video.validate().is_err());
        video.video.as_mut().unwrap().max_height = 720;
        video.video.as_mut().unwrap().normalize = false;
        assert!(video.validate().is_err());

        let mut blender = EncodingRecipe {
            version: 1,
            kind: JobKind::Blender,
            quality: 80,
            video: None,
            blender: Some(BlenderParams {
                frame: -1,
                format: "png".into(),
                engine: None,
            }),
        };
        assert!(blender.validate().is_err());
        blender.blender.as_mut().unwrap().frame = 1_000_001;
        assert!(blender.validate().is_err());
        blender.blender.as_mut().unwrap().frame = 1;
        blender.blender.as_mut().unwrap().format = "webp".into();
        assert!(blender.validate().is_err());
        blender.blender.as_mut().unwrap().format = "png".into();
        blender.blender.as_mut().unwrap().engine = Some("NOT_AN_ENGINE".into());
        assert!(blender.validate().is_err());
    }

    #[test]
    fn builtin_templates_are_valid_and_have_stable_ids() {
        let templates = EncodingRecipe::builtin_templates();
        assert_eq!(
            templates
                .iter()
                .map(|template| template.id.as_str())
                .collect::<Vec<_>>(),
            ["avif", "jxl", "video-web", "video-mobile", "blender"]
        );
        assert!(
            templates
                .iter()
                .all(|template| template.recipe.validate().is_ok())
        );

        assert_eq!(templates[0].recipe.quality, 80);
        assert_eq!(templates[1].recipe.quality, 80);
        assert_eq!(templates[2].recipe.video.as_ref().unwrap().crf, 23);
        assert_eq!(templates[2].recipe.video.as_ref().unwrap().max_height, 0);
        assert!(!templates[2].recipe.video.as_ref().unwrap().av1);
        assert_eq!(templates[3].recipe.video.as_ref().unwrap().crf, 28);
        assert_eq!(templates[3].recipe.video.as_ref().unwrap().max_height, 720);
        assert_eq!(templates[4].recipe.blender.as_ref().unwrap().frame, 1);
        assert_eq!(templates[4].recipe.blender.as_ref().unwrap().format, "png");
        assert!(
            templates[4]
                .recipe
                .blender
                .as_ref()
                .unwrap()
                .engine
                .is_none()
        );
    }

    #[test]
    fn limits_match_recipe_validation_boundaries() {
        assert_eq!(
            EncodingLimits::default(),
            EncodingLimits {
                image_quality_min: 1,
                image_quality_max: 100,
                video_crf_min: 0,
                video_crf_max: 51,
                video_max_height: 8192,
                blender_max_frame: 1_000_000,
                batch_max_files: 25,
            }
        );
    }

    #[test]
    fn recipe_deserialization_rejects_unknown_fields() {
        let json = r#"{
            "version": 1,
            "kind": "avif",
            "quality": 80,
            "video": null,
            "blender": null,
            "unexpected": true
        }"#;
        assert!(serde_json::from_str::<EncodingRecipe>(json).is_err());
    }

    #[test]
    fn job_params_preserve_the_legacy_flat_shape() {
        let mut params = video_recipe().job_params();
        params.as_object_mut().unwrap().insert(
            ENCODING_METADATA_KEY.into(),
            serde_json::json!({
                "version": 1,
                "variant_id": "0123456789abcdef0123456789abcdef",
                "source_sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "preset": null
            }),
        );

        let legacy: VideoParams = serde_json::from_value(params).unwrap();
        assert_eq!(legacy.crf, 23);
        assert!(!legacy.av1);
        assert_eq!(legacy.max_height, 0);
    }

    #[test]
    fn metadata_validation_checks_version_hashes_and_preset_identity() {
        let valid = EncodingMetadata {
            version: 1,
            variant_id: "0123456789abcdef0123456789abcdef".into(),
            source_sha256: Some(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            ),
            preset: Some(EncodingPresetRef {
                id: 1,
                revision: 1,
                name: "Web".into(),
            }),
        };
        assert!(valid.validate().is_ok());

        let mut invalid = valid.clone();
        invalid.version = 2;
        assert!(invalid.validate().is_err());
        invalid = valid.clone();
        invalid.variant_id = "ABCDEF0123456789ABCDEF0123456789".into();
        assert!(invalid.validate().is_err());
        invalid = valid.clone();
        invalid.source_sha256 = Some(String::new());
        assert!(invalid.validate().is_err());
        invalid = valid.clone();
        invalid.preset.as_mut().unwrap().revision = 0;
        assert!(invalid.validate().is_err());
        invalid = valid;
        invalid.preset.as_mut().unwrap().id = 0;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn historical_metadata_omits_unknown_source_identity() {
        let json = r#"{
            "version": 1,
            "variant_id": "0123456789abcdef0123456789abcdef",
            "preset": null
        }"#;
        let metadata: EncodingMetadata = serde_json::from_str(json).unwrap();
        assert_eq!(metadata.source_sha256, None);
        assert!(metadata.validate().is_ok());

        let serialized = serde_json::to_value(metadata).unwrap();
        assert!(serialized.get("source_sha256").is_none());
    }
}
