// Lightweight rotating border glow shader for Runecall's footer Actions pill.
// Rune prepends the element-shader prelude (RuneShaderUniforms, RuneShaderIn, u_rune,
// rune_param, rune_from_srgb).
//
// Params:
//   0: accent linear red
//   1: accent linear green
//   2: accent linear blue
//   3: is_light (1.0 for light themes, 0.0 for dark themes)
//   4: glow linear red (vivid accent variant on light themes, accent on dark)
//   5: glow linear green
//   6: glow linear blue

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

    let accent = vec3<f32>(rune_param(0u), rune_param(1u), rune_param(2u));
    let is_light = clamp(rune_param(3u), 0.0, 1.0);
    let glow = vec3<f32>(rune_param(4u), rune_param(5u), rune_param(6u));

    let ang = atan2(p.y, p.x);
    let phase = u_rune.time * 2.0 + 0.85;
    let wave = max(0.5 + 0.5 * cos(ang - phase), 0.0);
    let core = pow(wave, 14.0);

    // Crisp border band plus a soft inner edge halo; center stays transparent so text reads
    // clean. Light themes run Carbon-style: a quiet static border underneath (set in view.rs)
    // and a dominant animated ring in a vivid accent variant with a near-white comet head, so
    // the moving outline reads bright on near-white panels where luminance glow is impossible.
    // The dark branch keeps the exact original expressions (constant exponents and edges) so
    // dark themes render byte-identically.
    var ring: f32;
    var inner: f32;
    var arc: f32;
    var arc2: f32;
    var ring_strength: f32;
    var inner_strength: f32;
    var rgb: vec3<f32>;
    if (is_light > 0.5) {
        ring = 1.0 - smoothstep(0.0, 2.5, abs(d));
        inner = (1.0 - smoothstep(0.0, 7.0, max(-d, 0.0))) * step(d, 0.5);
        arc = pow(wave, 2.2);
        arc2 = pow(max(0.5 + 0.5 * cos(ang - phase + 3.14159265), 0.0), 3.0) * 0.5;
        ring_strength = 1.0;
        inner_strength = 0.5;
        rgb = mix(glow, vec3<f32>(1.0, 1.0, 1.0), core * 0.85);
    } else {
        ring = 1.0 - smoothstep(0.0, 1.35, abs(d));
        inner = (1.0 - smoothstep(0.0, 4.5, max(-d, 0.0))) * step(d, 0.5);
        arc = pow(wave, 4.0);
        arc2 = pow(max(0.5 + 0.5 * cos(ang - phase + 3.14159265), 0.0), 6.0) * 0.28;
        ring_strength = mix(0.92, 0.95, is_light);
        inner_strength = mix(0.28, 0.30, is_light);
        rgb = mix(accent, vec3<f32>(1.0, 1.0, 1.0), core * (1.0 - is_light * 0.55) * 0.48);
    }

    let glow_intensity = clamp(arc + arc2, 0.0, 1.0);

    let ring_alpha = ring * ring_strength * glow_intensity;
    let inner_alpha = inner * inner_strength * glow_intensity;
    let alpha = clamp(ring_alpha + inner_alpha, 0.0, 1.0);

    return vec4<f32>(rgb * alpha, alpha);
}
