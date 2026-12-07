//! Local display look of the world camera. It never reaches the game snapshot.
use bevy::{
    post_process::{
        bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
        effect_stack::Vignette,
    },
    prelude::*,
};

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct WorldLook {
    /// Share of bright light scattered around its source; zero switches bloom off.
    pub bloom: f32,
    /// Brightness a pixel must exceed before it scatters any light.
    pub bloom_threshold: f32,
    /// Darkening of the frame towards its corners, from none at zero to full at one.
    pub vignette: f32,
}
impl Default for WorldLook {
    fn default() -> Self {
        Self {
            bloom: 0.,
            bloom_threshold: 0.6,
            vignette: 0.,
        }
    }
}
impl WorldLook {
    pub fn new(bloom: f32, bloom_threshold: f32, vignette: f32) -> Result<Self, &'static str> {
        if ![bloom, bloom_threshold, vignette]
            .into_iter()
            .all(|v| v.is_finite() && (0. ..=4.).contains(&v))
        {
            return Err("Invalid world look");
        }
        Ok(Self {
            bloom,
            bloom_threshold,
            vignette: vignette.min(1.),
        })
    }
    fn bloom(&self) -> Bloom {
        Bloom {
            intensity: self.bloom,
            prefilter: BloomPrefilter {
                threshold: self.bloom_threshold,
                threshold_softness: 0.3,
            },
            composite_mode: BloomCompositeMode::Additive,
            ..Bloom::NATURAL
        }
    }
    fn vignette(&self) -> Vignette {
        Vignette {
            intensity: self.vignette,
            ..default()
        }
    }
}

/// Whether the graphics device can render the float textures bloom needs.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct BloomAvailable(pub bool);

/// Keeps the world camera's effects in step with the requested look.
pub fn apply(
    look: Res<WorldLook>,
    bloom: Res<BloomAvailable>,
    mut commands: Commands,
    cameras: Query<Entity, With<crate::assets::AssetCamera>>,
    added: Query<(), Added<crate::assets::AssetCamera>>,
) {
    if !look.is_changed() && added.is_empty() {
        return;
    }
    for camera in &cameras {
        let mut camera = commands.entity(camera);
        camera.insert(look.vignette());
        if bloom.0 && look.bloom > 0. {
            camera.insert(look.bloom());
        } else {
            camera.remove::<Bloom>();
        }
    }
}

pub struct WorldLookPlugin;
impl Plugin for WorldLookPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WorldLook>()
            .init_resource::<BloomAvailable>()
            .add_systems(Update, apply);
    }
}
