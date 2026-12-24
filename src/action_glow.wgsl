// Lightweight rotating border glow shader for Runecall's footer Actions pill.
// Rune prepends the element-shader prelude (RuneShaderUniforms, RuneShaderIn, u_rune,
// rune_param, rune_from_srgb).
//
// Params:
//   0: accent linear red
//   1: accent linear green
//   2: accent linear blue
//   3: is_light (1.0 for light themes, 0.0 for dark themes)

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = max(u_rune.size, vec2<f32>(1.0, 1.0));
    let half = size * 0.5;
    let p = (in.uv - vec2<f32>(0.5, 0.5)) * size;
    let radius = min(6.5, min(half.x, half.y) - 0.5);
    let d = sd_rounded_box(p, half - vec2<f32>(0.75, 0.75), radius);

    // Crisp border band plus a soft inner edge halo; center stays transparent so text reads clean.
    let ring = 1.0 - smoothstep(0.0, 1.35, abs(d));
    let inner = (1.0 - smoothstep(0.0, 4.5, max(-d, 0.0))) * step(d, 0.5);

    let ang = atan2(p.y, p.x);
    let phase = u_rune.time * 2.0 + 0.85;
    let wave = max(0.5 + 0.5 * cos(ang - phase), 0.0);
    let arc = pow(wave, 4.0);
    let core = pow(wave, 14.0);
    let arc2 = pow(max(0.5 + 0.5 * cos(ang - phase + 3.14159265), 0.0), 6.0) * 0.28;

    let accent = vec3<f32>(rune_param(0u), rune_param(1u), rune_param(2u));
    let is_light = clamp(rune_param(3u), 0.0, 1.0);

    let glow_intensity = clamp(arc + arc2, 0.0, 1.0);
    let rgb = mix(accent, vec3<f32>(1.0, 1.0, 1.0), core * (1.0 - is_light * 0.75) * 0.48);

    let ring_alpha = ring * mix(0.92, 0.82, is_light) * glow_intensity;
    let inner_alpha = inner * mix(0.28, 0.16, is_light) * glow_intensity;
    let alpha = clamp(ring_alpha + inner_alpha, 0.0, 1.0);

    return vec4<f32>(rgb * alpha, alpha);
}
