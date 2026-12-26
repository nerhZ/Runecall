// Lightweight full-refresh-rate loading spinner shader for Runecall's plugin UI.
// Rune prepends the element-shader prelude (RuneShaderUniforms, RuneShaderIn, u_rune,
// rune_param, rune_from_srgb).
//
// Params:
//   0: spinner linear red
//   1: spinner linear green
//   2: spinner linear blue

const TWO_PI: f32 = 6.2831853;

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = max(u_rune.size, vec2<f32>(1.0, 1.0));
    let min_dim = min(size.x, size.y);
    let p = (in.uv - vec2<f32>(0.5, 0.5)) * size;
    let dist = length(p);

    let stroke = clamp(min_dim * 0.135, 1.8, 2.8);
    let radius = min_dim * 0.5 - stroke * 0.6 - 0.5;
    let ring = 1.0 - smoothstep(stroke * 0.5 - 0.45, stroke * 0.5 + 0.45, abs(dist - radius));

    // Smooth rotating arc (~108 degrees) with soft rounded leading/trailing fade.
    let angle = atan2(p.y, p.x);
    let head = u_rune.time * 7.8;
    let delta = fract((head - angle) / TWO_PI) * TWO_PI;
    let arc_len = 1.88;
    let tail = 1.0 - smoothstep(arc_len - 0.25, arc_len + 0.25, delta);
    let lead = smoothstep(0.0, 0.12, delta);
    let arc = tail * lead;

    let color = vec3<f32>(rune_param(0u), rune_param(1u), rune_param(2u));
    let alpha = clamp(ring * (0.20 + 0.80 * arc), 0.0, 1.0);
    return vec4<f32>(color * alpha, alpha);
}
