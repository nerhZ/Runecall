//! Frutiger Aero hybrid baked panorama + lightweight live WGSL backdrop.
//!
//! The static panorama (sky, clouds, skyline, bridge, cliff, meadow, boulders, daisies, tree
//! trunk, and leaf canopy) is baked once into `src/aero_base.png` (`960x608`, 1x) from
//! `src/aero_bake.wgsl` via `--scene aero-base`. At runtime, `src/aero_water.wgsl` samples that
//! texture on `t_tex0` and composites only the lightweight animated elements (water ripples and
//! caustics, falling waterfall streaks, subtle god-ray/breeze shimmer, frosted readability veil,
//! 8 mirror-reflective 3D soap bubbles, Vista header gloss, and inner glass rim) with zero
//! multi-octave noise loops so GPU compilation finishes almost immediately.
//!
//! An embedded pixel-exact `t = 0` first-frame PNG (`src/aero_backdrop.png`) is shown immediately
//! while compiling, on CPU fallback, and under reduced motion (without decoding the base texture
//! or compiling the shader under reduced motion). Live animation time is driven by a caller-owned
//! `Live<f32>` uniform that stays at `0.0` until the shader reports ready and resets to `0.0` on
//! every open, hide, close, or theme switch so every session begins seamlessly from frame 0.

use std::cell::Cell;
use std::sync::OnceLock;

use rune::{El, ElementShader, Live, Pixels, ShaderSpec, ShaderStatus, SurfaceFit, el};

use crate::theme::{self, CARD_RADIUS};

/// WGSL source for the lightweight live Frutiger Aero shader (Rune appends its prelude).
pub const WATER_SHADER: &str = include_str!("aero_water.wgsl");

/// WGSL source for the full static panorama bake shader used to regenerate [`BASE_SCENE_PNG`].
pub const BAKE_SHADER: &str = include_str!("aero_bake.wgsl");

/// Embedded static panorama PNG (`960x608`, full opacity, no bubbles/caustics/veil) sampled on
/// `t_tex0` by [`WATER_SHADER`].
pub const BASE_SCENE_PNG: &[u8] = include_bytes!("aero_base.png");

/// Embedded pixel-exact `t = 0` first-frame backdrop PNG (`960x608`, full opacity), shown while
/// the GPU shader compiles on cold start, on CPU fallback, or under reduced motion.
pub const FIRST_FRAME_PNG: &[u8] = include_bytes!("aero_backdrop.png");

/// Snapshot-fixture selector for raw unclipped Frutiger Aero generator scenes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AeroRawScene {
    #[default]
    None,
    /// Renders `src/aero_bake.wgsl` directly to regenerate [`BASE_SCENE_PNG`].
    Base,
    /// Renders `src/aero_water.wgsl` + [`BASE_SCENE_PNG`] at `t = 0` to regenerate
    /// [`FIRST_FRAME_PNG`].
    FirstFrame,
}

/// Cached content-hashed [`ShaderSpec`] for the live Frutiger Aero backdrop shader.
pub fn shader_spec() -> ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(WATER_SHADER)).clone()
}

/// Cached content-hashed [`ShaderSpec`] for the static panorama bake shader.
pub fn bake_shader_spec() -> ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(BAKE_SHADER)).clone()
}

/// Lazily decoded static panorama [`Pixels`] bound to `t_tex0` for [`WATER_SHADER`].
pub fn base_scene_texture() -> Option<&'static Pixels> {
    static TEXTURE: OnceLock<Option<Pixels>> = OnceLock::new();
    TEXTURE
        .get_or_init(|| {
            crate::platform::png_util::decode_png(BASE_SCENE_PNG)
                .ok()
                .map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba))
        })
        .as_ref()
}

/// Lazily decoded `t = 0` first-frame backdrop [`Pixels`].
pub fn first_frame_snapshot() -> Option<&'static Pixels> {
    static SNAPSHOT: OnceLock<Option<Pixels>> = OnceLock::new();
    SNAPSHOT
        .get_or_init(|| {
            crate::platform::png_util::decode_png(FIRST_FRAME_PNG)
                .ok()
                .map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba))
        })
        .as_ref()
}

fn live_shader(clock: bool, anim_time: Option<&Live<f32>>) -> ElementShader {
    let mut shader = ElementShader::new(shader_spec()).clock(clock);
    if let Some(base) = base_scene_texture() {
        shader = shader.texture(base);
    }
    if let Some(t) = anim_time {
        shader = shader.live_f32(t);
    }
    shader
}

/// Per-session state tracking the Frutiger Aero shader readiness and elapsed animation time.
#[derive(Debug)]
pub struct AeroBackdropState {
    /// Latest WGSL shader pipeline status observed during `view()`.
    pub shader_status: Cell<ShaderStatus>,
    /// Whether the runtime reported permanent software CPU rendering (`RenderTier::SoftwareCpu`).
    pub software_cpu: Cell<bool>,
    /// Elapsed animation seconds passed directly into WGSL as param `0` (`rune_param(0u)`).
    /// Driven purely from the monotonic `AppSpec::poll` wall clock rather than subtracting
    /// `rt.clock` from `u_rune.time` (`rt.t`), which pauses while the window is hidden or idle.
    pub anim_time: Live<f32>,
    /// Monotonic `AppSpec::poll` clock captured when animation began for the current open.
    start_clock: Cell<Option<f64>>,
}

impl Default for AeroBackdropState {
    fn default() -> Self {
        Self {
            shader_status: Cell::new(ShaderStatus::Pending),
            software_cpu: Cell::new(false),
            anim_time: Live::new(0.0),
            start_clock: Cell::new(None),
        }
    }
}

impl AeroBackdropState {
    /// Resets readiness and clears elapsed time so the next open or activation begins cleanly
    /// from the exact first frame (`t = 0.0`).
    pub fn reset(&mut self) {
        self.shader_status.set(ShaderStatus::Pending);
        self.software_cpu.set(false);
        self.start_clock.set(None);
        self.anim_time.set(0.0);
    }

    /// Records the latest observed shader status and software-CPU tier from `view()`. Whenever
    /// the shader leaves [`ShaderStatus::Ready`] or falls back to permanent software CPU
    /// rendering, clears `start_clock` and resets `anim_time` to `0.0` so recovery starts cleanly
    /// from frame 0 without jumping.
    pub fn observe(&self, shader_status: ShaderStatus, software_cpu: bool) {
        self.shader_status.set(shader_status);
        self.software_cpu.set(software_cpu);
        if !shader_status.is_ready() || software_cpu {
            self.start_clock.set(None);
            self.anim_time.set(0.0);
        }
    }

    /// Whether the WGSL shader pipeline last reported [`ShaderStatus::Ready`].
    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        self.shader_status.get().is_ready()
    }

    /// Records the first `now` (monotonic seconds from `AppSpec::poll`) as the animation origin
    /// for the current open and publishes the elapsed seconds into [`Self::anim_time`].
    pub fn advance(&mut self, now: f64) {
        let start = match self.start_clock.get() {
            Some(existing) => existing,
            None => {
                self.start_clock.set(Some(now));
                now
            }
        };
        self.anim_time.set((now - start).max(0.0) as f32);
    }

    /// Latched monotonic start clock for the current open, if any.
    #[cfg(test)]
    pub fn start_clock(&self) -> Option<f64> {
        self.start_clock.get()
    }
}

/// Full-card Frutiger Aero backdrop. Rendered as a separate absolute layer underneath the UI so
/// the content tree stays unchanged and text sits cleanly above the scene.
///
/// While the WGSL pipeline compiles asynchronously, under reduced motion, on permanent software
/// CPU fallback, or if compilation fails, `"aero-water"` shows [`first_frame_snapshot`] (`t = 0`).
/// `.clock(true)` is enabled only once the shader reports [`ShaderStatus::Ready`] on a non-CPU
/// renderer so loading, failure, and software rendering never spin vsync frames continuously.
pub fn backdrop(
    state: &AeroBackdropState,
    reduced_motion: bool,
    shader_status: ShaderStatus,
    render_tier: Option<rune::RenderTier>,
) -> El {
    let software_cpu = render_tier == Some(rune::RenderTier::SoftwareCpu);
    state.observe(shader_status, software_cpu);
    let shader_ready = shader_status.is_ready();
    let shader_failed = shader_status == ShaderStatus::Failed;
    let headless = rune::is_headless();

    let mut water = el()
        .key("aero-water")
        .w_full()
        .h_full()
        .fill(theme::panel_solid());

    if headless {
        // Headless verification snapshots always execute the live WGSL shader directly at t = 0.
        water = water.shader(live_shader(false, None));
    } else if reduced_motion || shader_failed || software_cpu {
        // Static t = 0 first-frame snapshot with no shader clock or continuous vsync spin.
        if let Some(pixels) = first_frame_snapshot() {
            water = water.pixels_fit(pixels, SurfaceFit::Fill);
        } else if !shader_failed && !software_cpu {
            water = water.shader(live_shader(false, None));
        }
    } else {
        // While compiling, attach the t = 0 PNG as the unshaded fallback so loading never flashes
        // blank, and keep clock(false) until Ready so compiling never spins vsync frames. Once
        // ready, drop the redundant image fill and enable clock(true) alongside `state.anim_time`.
        if !shader_ready && let Some(pixels) = first_frame_snapshot() {
            water = water.pixels_fit(pixels, SurfaceFit::Fill);
        }
        water = water.shader(live_shader(shader_ready, Some(&state.anim_time)));
    }

    el().key("aero-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .fill(theme::panel_solid())
        .opacity(theme::panel_opacity_fraction())
        .child(water)
}

/// Full-bleed unclipped static bake element used exclusively by `--scene aero-base` to
/// regenerate [`BASE_SCENE_PNG`] directly from [`BAKE_SHADER`].
pub fn backdrop_base_raw() -> El {
    el().key("aero-base")
        .w_full()
        .h_full()
        .fill(theme::panel_solid())
        .shader(ElementShader::new(bake_shader_spec()).clock(false))
}

/// Full-bleed unclipped `t = 0` live hybrid shader element used exclusively by
/// `--scene aero-backdrop` to regenerate [`FIRST_FRAME_PNG`] from [`WATER_SHADER`] +
/// [`BASE_SCENE_PNG`].
pub fn backdrop_raw() -> El {
    el().key("aero-water")
        .w_full()
        .h_full()
        .fill(theme::panel_solid())
        .shader(live_shader(false, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_shader_is_a_lightweight_hybrid_fragment_with_bubbles() {
        assert!(WATER_SHADER.contains("fn fs_main"));
        assert!(WATER_SHADER.contains("rune_tex0_srgb"));
        assert!(!WATER_SHADER.contains("u_rune.time"));
        assert!(WATER_SHADER.contains("rune_param(0u)"));
        assert!(WATER_SHADER.contains("aero_bubbles"));
        assert!(!WATER_SHADER.contains("aero_draw_fish"));
        assert!(!WATER_SHADER.contains("aero_fbm"));
    }

    #[test]
    fn bake_shader_contains_static_panorama_without_bubbles() {
        assert!(BAKE_SHADER.contains("fn fs_main"));
        assert!(BAKE_SHADER.contains("aero_grass_layer"));
        assert!(BAKE_SHADER.contains("aero_tree_trunk"));
        assert!(BAKE_SHADER.contains("aero_corner_leaves"));
        assert!(BAKE_SHADER.contains("aero_single_boulder"));
        assert!(!BAKE_SHADER.contains("aero_bubbles"));
        assert!(!BAKE_SHADER.contains("aero_draw_fish"));
    }

    #[test]
    fn base_scene_texture_decodes_to_card_dimensions() {
        let pixels = base_scene_texture().expect("embedded base panorama PNG should decode");
        assert_eq!(
            pixels.size(),
            (960, 608),
            "embedded base panorama should match the 960x608 card dimensions"
        );
    }

    #[test]
    fn first_frame_snapshot_decodes_to_card_dimensions() {
        let pixels = first_frame_snapshot().expect("embedded first-frame PNG should decode");
        assert_eq!(
            pixels.size(),
            (960, 608),
            "embedded first-frame snapshot should match the 960x608 card dimensions"
        );
    }

    #[test]
    fn aero_state_advances_from_zero_and_resets_across_hidden_gaps() {
        let mut state = AeroBackdropState::default();
        assert_eq!(state.start_clock(), None);
        assert!(!state.is_ready());
        assert!(!state.software_cpu.get());
        assert_eq!(state.anim_time.get(), 0.0);

        state.observe(ShaderStatus::Ready, false);
        assert!(state.is_ready());
        state.advance(12.5);
        assert_eq!(state.start_clock(), Some(12.5));
        assert_eq!(state.anim_time.get(), 0.0);
        // Backwards clock ticks clamp cleanly to 0.0.
        state.advance(10.0);
        assert_eq!(state.anim_time.get(), 0.0);
        state.advance(15.0);
        assert_eq!(state.anim_time.get(), 2.5);

        // GPU loss / reset (Ready -> Pending) clears start_clock and anim_time immediately.
        state.observe(ShaderStatus::Pending, false);
        assert!(!state.is_ready());
        assert_eq!(state.start_clock(), None);
        assert_eq!(state.anim_time.get(), 0.0);

        state.observe(ShaderStatus::Ready, false);
        state.advance(200.0);
        assert_eq!(state.start_clock(), Some(200.0));
        assert_eq!(state.anim_time.get(), 0.0);
        state.advance(200.75);
        assert_eq!(state.anim_time.get(), 0.75);

        // Permanent software CPU fallback clears start_clock and anim_time.
        state.observe(ShaderStatus::Ready, true);
        assert!(state.software_cpu.get());
        assert_eq!(state.start_clock(), None);
        assert_eq!(state.anim_time.get(), 0.0);

        state.reset();
        assert!(!state.is_ready());
        assert!(!state.software_cpu.get());
        assert_eq!(state.start_clock(), None);
        assert_eq!(state.anim_time.get(), 0.0);
    }
}
