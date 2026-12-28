// Lightweight live Frutiger Aero shader for Runecall's Aero theme.
// Rune prepends the element-shader prelude (RuneShaderUniforms, RuneShaderIn, u_rune,
// rune_tex0_srgb, rune_param, rune_from_srgb), so this file only defines helpers plus fs_main.
//
// Samples the pre-baked static panorama (`src/aero_base.png` bound on `t_tex0`) and composites
// only the animated elements with zero multi-octave noise loops so GPU compilation finishes
// almost instantaneously: gentle water wave distortion, perspective caustics, sun-path sparkles,
// falling waterfall foam streaks, subtle god-ray and meadow-breeze shimmer, 8 mirror-reflective
// 3D soap bubbles drifting behind the frosted readability veil, Vista header gloss, and inner
// white glass rim.

// Sweeping diagonal left bank sloping down into the lower-right foreground.
fn aero_hill_y(x: f32) -> f32 {
    let s = clamp(x / 0.62, 0.0, 1.0);
    let slope = 0.295 * pow(max(1.0 - s, 0.0), 1.85);
    let right_rise = 0.024 * exp(-pow(abs((x - 1.0) / 0.22), 2.0));
    let undul = 0.008 * sin(x * 7.2 + 0.5) + 0.004 * sin(x * 16.5 - 1.2);
    return 0.924 - slope - right_rise + undul;
}

// Porter-Duff "over" blend in premultiplied RGBA.
fn aero_over(dst: vec4<f32>, src_rgb: vec3<f32>, src_a: f32) -> vec4<f32> {
    let a = clamp(src_a, 0.0, 1.0);
    return vec4<f32>(src_rgb * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

// Loop-free analytical spherical environment map for mirror-reflective Frutiger Aero bubbles.
fn aero_bubble_env(r: vec3<f32>, time: f32) -> vec3<f32> {
    let up = -r.y;
    let lon = atan2(r.x, -r.z);

    let sky_t = clamp(up, 0.0, 1.0);
    var sky = mix(vec3<f32>(0.76, 0.96, 1.0), vec3<f32>(0.10, 0.62, 0.99), pow(sky_t, 0.48));
    sky = mix(sky, vec3<f32>(0.01, 0.26, 0.78), pow(sky_t, 1.45));

    let c1 = sin(lon * 2.2 - time * 0.05 + sky_t * 3.8);
    let c2 = cos(lon * 3.9 - time * 0.03 - sky_t * 2.6 + c1 * 0.9);
    let c_n = 0.5 + 0.30 * c1 + 0.20 * c2;
    let c_mask = smoothstep(0.46, 0.76, c_n) * smoothstep(0.02, 0.24, sky_t) * (1.0 - smoothstep(0.75, 0.98, sky_t));
    sky = mix(sky, vec3<f32>(1.0, 0.995, 0.97), c_mask * 0.94);

    let tree_zone = (1.0 - smoothstep(-0.78, -0.30, r.x)) * smoothstep(0.12, 0.64, up);
    let leaf_pat = 0.5 + 0.30 * sin(lon * 9.0 + up * 11.0) + 0.20 * cos(lon * 15.0 - up * 14.0);
    let leaf_m = tree_zone * smoothstep(0.38, 0.66, leaf_pat);
    sky = mix(sky, mix(vec3<f32>(0.05, 0.34, 0.04), vec3<f32>(0.50, 0.88, 0.14), leaf_pat), leaf_m * 0.88);

    let sun_dir = normalize(vec3<f32>(-0.56, -0.54, 0.63));
    let sun_dot = max(dot(r, sun_dir), 0.0);
    sky = sky + vec3<f32>(1.0, 0.98, 0.85) * pow(sun_dot, 8.0) * 0.65;
    sky = sky + vec3<f32>(1.0, 1.0, 0.98) * pow(sun_dot, 48.0) * 1.15;

    let down = clamp(-up, 0.0, 1.0);
    var ground = mix(vec3<f32>(0.18, 0.92, 0.99), vec3<f32>(0.01, 0.42, 0.84), smoothstep(0.0, 0.34, down));
    let wave_s = 0.5 + 0.5 * sin(lon * 10.0 + down * 38.0 - time * 1.2);
    ground = ground + vec3<f32>(0.36, 0.52, 0.58) * pow(wave_s, 4.0) * (1.0 - smoothstep(0.18, 0.45, down)) * 0.48;
    let grass_n = 0.5 + 0.28 * sin(lon * 7.5 + down * 9.0) + 0.22 * cos(lon * 12.0 - down * 11.0);
    let meadow_ref = mix(vec3<f32>(0.46, 0.88, 0.12), vec3<f32>(0.04, 0.36, 0.04), smoothstep(0.26, 0.82, down));
    ground = mix(ground, meadow_ref * (0.84 + 0.32 * grass_n), smoothstep(0.22, 0.44, down));

    let seam = exp(-pow(abs(up) / 0.075, 2.0));
    let env = mix(ground, sky, smoothstep(-0.035, 0.035, up));
    return clamp(mix(env, vec3<f32>(0.92, 0.995, 1.0), seam * 0.72), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn aero_iridescence(t: f32) -> vec3<f32> {
    let a = vec3<f32>(0.60, 0.68, 0.78);
    let b = vec3<f32>(0.42, 0.36, 0.40);
    let c = vec3<f32>(1.0, 1.0, 1.0);
    let d = vec3<f32>(0.00, 0.33, 0.67);
    return clamp(a + b * cos(6.28318 * (c * t + d)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn aero_single_bubble(p: vec2<f32>, center: vec2<f32>, radius: f32, time: f32, phase: f32) -> vec4<f32> {
    let q = p - center;
    let d = length(q);
    if (d > radius * 1.12) {
        return vec4<f32>(0.0);
    }
    let u = q / max(radius, 0.001);
    let r2 = dot(u, u);
    let aa = max(0.0018, radius * 0.032);
    let disk = 1.0 - smoothstep(radius - aa, radius + aa, d);
    if (disk <= 0.001) {
        return vec4<f32>(0.0);
    }

    let r = sqrt(min(r2, 1.0));
    let nz = sqrt(max(0.0, 1.0 - min(r2, 1.0)));
    let n = vec3<f32>(u.x, u.y, nz);
    let refl = reflect(vec3<f32>(0.0, 0.0, -1.0), n);

    let env = aero_bubble_env(refl, time);
    let fresnel = pow(max(1.0 - nz, 0.0001), 1.85);
    let rim_bright = pow(max(1.0 - nz, 0.0001), 7.5);
    let ang = atan2(u.y, u.x);
    let film_t = nz * 1.55 + sin(ang * 2.0 + time * 0.35 + phase) * 0.35 + phase * 0.21;
    let film = aero_iridescence(film_t);

    let inner_contrast = smoothstep(0.58, 0.86, r) * (1.0 - smoothstep(0.90, 0.99, r));

    let arc_r = length(u - vec2<f32>(0.08, 0.12));
    let win_angle = 1.0 - smoothstep(-0.74, -0.34, u.x * 0.68 + u.y * 0.72);
    let win_band = (1.0 - smoothstep(0.045, 0.095, abs(arc_r - 0.72))) * win_angle;
    let win_cut = smoothstep(0.018, 0.068, abs((u.x - u.y) * 0.55));
    let sky_window = win_band * (0.72 + 0.28 * win_cut);

    let bounce_arc_r = length(u - vec2<f32>(-0.10, -0.10));
    let bounce_ang = smoothstep(0.32, 0.80, u.x * 0.68 + u.y * 0.72);
    let bounce_arc = (1.0 - smoothstep(0.04, 0.11, abs(bounce_arc_r - 0.74))) * bounce_ang;

    let hi_dir = normalize(vec3<f32>(-0.48, -0.54, 0.69));
    let spec_soft = pow(max(dot(n, hi_dir), 0.0), 20.0);
    let spec_sharp = pow(max(dot(n, hi_dir), 0.0), 130.0);
    let glint2_d = length(u - vec2<f32>(-0.22, -0.56));
    let glint2 = 1.0 - smoothstep(0.032, 0.085, glint2_d);
    let glint3_d = length(u - vec2<f32>(-0.60, -0.18));
    let glint3 = 1.0 - smoothstep(0.024, 0.062, glint3_d);

    var rgb = mix(env, film, clamp(0.22 + fresnel * 0.50, 0.0, 0.76));
    rgb = mix(rgb, rgb * vec3<f32>(0.42, 0.66, 0.90), inner_contrast * 0.56);
    let irid_rim = smoothstep(0.54, 0.96, r) * smoothstep(-0.3, 0.7, u.x - u.y * 0.4);
    rgb = mix(rgb, film * 1.15, irid_rim * 0.58);
    rgb = rgb + vec3<f32>(1.0, 1.0, 0.99) * (sky_window * 0.95 + spec_soft * 0.32 + spec_sharp * 1.45 + glint2 * 0.92 + glint3 * 0.78 + rim_bright * 0.98);
    rgb = rgb + vec3<f32>(0.54, 1.0, 0.86) * bounce_arc * 0.78;
    rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));

    let base_a = 0.09 + fresnel * 0.56 + inner_contrast * 0.30 + rim_bright * 0.78
        + sky_window * 0.80 + spec_sharp * 0.98 + glint2 * 0.78 + glint3 * 0.66 + bounce_arc * 0.56;
    let alpha = clamp(base_a * disk, 0.0, 0.97);
    return vec4<f32>(rgb, alpha);
}

// Curated hero + drifting mirror-reflective bubbles, returning premultiplied RGBA.
fn aero_bubbles(p: vec2<f32>, time: f32, aspect: f32) -> vec4<f32> {
    var out = vec4<f32>(0.0);

    let hero_c = vec2<f32>(
        0.285 * aspect + sin(time * 0.32) * 0.012,
        0.382 + cos(time * 0.27) * 0.010,
    );
    let b_hero = aero_single_bubble(p, hero_c, 0.098, time, 0.35);
    out = aero_over(out, b_hero.rgb, b_hero.a);

    let b2_c = vec2<f32>(
        0.652 * aspect + cos(time * 0.28 + 1.1) * 0.014,
        0.212 + sin(time * 0.24 + 0.5) * 0.009,
    );
    let b2 = aero_single_bubble(p, b2_c, 0.048, time, 1.7);
    out = aero_over(out, b2.rgb, b2.a);

    let b3_c = vec2<f32>(
        0.842 * aspect + sin(time * 0.25 + 2.2) * 0.010,
        0.130 + cos(time * 0.22 + 0.8) * 0.008,
    );
    let b3 = aero_single_bubble(p, b3_c, 0.038, time, 2.8);
    out = aero_over(out, b3.rgb, b3.a);

    // Five smaller drifting bubbles in strictly non-overlapping horizontal lanes, all starting
    // low over the turquoise water at t = 0 so they never overlap each other or the hero orbs.
    let lanes = array<vec4<f32>, 5>(
        vec4<f32>(0.135, 0.65, 0.019, 0.015),
        vec4<f32>(0.415, 0.74, 0.024, 0.016),
        vec4<f32>(0.545, 0.64, 0.021, 0.018),
        vec4<f32>(0.745, 0.76, 0.024, 0.015),
        vec4<f32>(0.915, 0.68, 0.017, 0.017),
    );
    for (var i = 0u; i < 5u; i = i + 1u) {
        let fi = f32(i);
        let b = lanes[i];
        let phase0 = (0.92 - b.y) / 0.86;
        let x = b.x * aspect + sin(time * (0.28 + fi * 0.05) + fi * 1.4) * 0.014;
        let y = 0.92 - fract(phase0 + time * b.w) * 0.86;
        let bi = aero_single_bubble(p, vec2<f32>(x, y), b.z, time, fi * 0.9 + 0.6);
        let fade = smoothstep(0.06, 0.16, y) * (1.0 - smoothstep(0.82, 0.92, y));
        out = aero_over(out, bi.rgb, bi.a * 0.80 * fade);
    }

    return out;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let time = max(rune_param(0u), 0.0);
    let aspect = max(u_rune.size.x / max(u_rune.size.y, 1.0), 0.1);
    let p = vec2<f32>(uv.x * aspect, uv.y);
    let horizon = 0.568;
    let hill_top = aero_hill_y(uv.x);

    // Mask strictly over open water, fading cleanly away from shoreline, boulders, tree trunk,
    // tb1 boulder top, and submerged mossy cliff base.
    let r1_d = length((p - vec2<f32>(0.275 * aspect, aero_hill_y(0.275) + 0.012)) / vec2<f32>(0.072, 0.046));
    let r2_d = length((p - vec2<f32>(0.365 * aspect, aero_hill_y(0.365) + 0.010)) / vec2<f32>(0.050, 0.032));
    let r3_d = length((p - vec2<f32>(0.515 * aspect, aero_hill_y(0.515) - 0.002)) / vec2<f32>(0.056, 0.032));
    let tb1_d = length((p - vec2<f32>(0.036 * aspect, 0.678)) / vec2<f32>(0.068, 0.044));
    let rock_clear = smoothstep(0.86, 1.08, r1_d)
        * smoothstep(0.86, 1.08, r2_d)
        * smoothstep(0.86, 1.08, r3_d);
    let trunk_clear = smoothstep(0.044, 0.062, uv.x);
    let tb1_clear = smoothstep(0.86, 1.08, tb1_d);
    let in_cliff_x = smoothstep(0.595, 0.618, uv.x) * (1.0 - smoothstep(0.755, 0.778, uv.x));
    let cliff_clear = mix(1.0, smoothstep(horizon + 0.020, horizon + 0.036, uv.y), in_cliff_x);
    let water_mask = smoothstep(horizon - 0.001, horizon + 0.010, uv.y)
        * (1.0 - smoothstep(hill_top - 0.022, hill_top - 0.004, uv.y))
        * rock_clear
        * trunk_clear
        * tb1_clear
        * cliff_clear;

    // Perspective water coordinates shared by gentle wave distortion, caustics, and sparkles.
    let wy = max(uv.y - horizon, 0.002);
    let water_g = clamp(wy / max(0.95 - horizon, 0.001), 0.0, 1.0);
    let wz = 1.0 / (wy + 0.042);
    let rip_x = (uv.x - 0.5) * wz * 1.45;
    let rip_n1 = sin(wz * 2.3 + time * 0.85 + sin(rip_x * 2.2 - time * 0.45) * 1.6);
    let rip_n2 = cos(wz * 4.1 - time * 0.62 + rip_x * 1.7);
    let ripple = 0.5 + 0.5 * (rip_n1 * 0.6 + rip_n2 * 0.4);
    let wave_dx = (rip_n1 * 0.0026 + rip_n2 * 0.0014) * water_g * water_mask
        * smoothstep(horizon + 0.006, horizon + 0.045, uv.y);

    // Sample the pre-baked static panorama from t_tex0 in sRGB working space.
    var color = rune_tex0_srgb(vec2<f32>(clamp(uv.x + wave_dx, 0.0, 1.0), uv.y)).rgb;

    // Animated perspective water caustics, sun-path sparkles, and soft ripple crests.
    if (water_mask > 0.001) {
        let cp = vec2<f32>(rip_x * 1.6 + time * 0.16, wz * 0.88 - time * 0.24);
        let w1 = abs(sin(cp.x * 2.1 + sin(cp.y * 1.7 + time * 0.35) * 1.4));
        let w2 = abs(sin(cp.y * 2.4 - cos(cp.x * 1.9 - time * 0.28) * 1.3));
        let caustic = pow(max(1.0 - min(w1, w2), 0.0), 4.0);

        let sun_path_x = 0.14 + water_g * 0.05;
        let sun_path_w = 0.030 + water_g * 0.14;
        let sun_path = 1.0 - smoothstep(0.0, sun_path_w, abs(uv.x - sun_path_x));
        let spark_mod = 0.5 + 0.5 * sin(uv.x * 120.0 + time * 1.6) * cos(wz * 14.0 - time * 1.1);
        let sparkle = pow(max(ripple, 0.0), 9.0) * (0.45 + 0.55 * spark_mod);
        let rip_hi = pow(max(ripple, 0.0), 5.0) * 0.12;

        let w_add = vec3<f32>(0.26, 0.46, 0.50) * caustic * smoothstep(0.04, 0.35, water_g) * 0.68
            + vec3<f32>(1.0, 0.99, 0.90) * (sun_path * sparkle * 0.60 + sparkle * 0.08)
            + vec3<f32>(0.86, 0.98, 1.0) * rip_hi;
        color = color + w_add * water_mask;
    }

    // Animated falling waterfall foam streaks and mist pulse at the cliff plume.
    let wf_cx = 0.665;
    let wf_w = 0.020 + 0.009 * smoothstep(horizon - 0.068, horizon + 0.022, uv.y);
    let wf_mask = (1.0 - smoothstep(wf_w * 0.48, wf_w, abs(uv.x - wf_cx)))
        * smoothstep(horizon - 0.064, horizon - 0.052, uv.y)
        * (1.0 - smoothstep(horizon + 0.015, horizon + 0.032, uv.y));
    if (wf_mask > 0.001) {
        let sx = (uv.x - wf_cx) * 240.0;
        let sy = uv.y * 52.0 - time * 3.8;
        let st = 0.5 + 0.5 * (0.6 * sin(sx * 1.3 + sin(sy * 0.9) * 1.1) + 0.4 * cos(sy * 1.9 + sx * 2.1));
        let streak = smoothstep(0.45, 0.92, st);
        color = mix(color, vec3<f32>(1.0, 1.0, 1.0), wf_mask * streak * 0.72);
    }
    let mist_d = length((uv - vec2<f32>(0.665, horizon + 0.022)) / vec2<f32>(0.054, 0.024));
    let mist_pulse = 0.5 + 0.5 * sin(time * 1.8 + uv.x * 40.0);
    let mist = (1.0 - smoothstep(0.0, 1.0, mist_d)) * (0.08 + 0.08 * mist_pulse);
    color = mix(color, vec3<f32>(0.98, 1.0, 1.0), mist);

    // Subtle animated upper-left god-ray shimmer.
    let sun_v = p - vec2<f32>(0.115 * aspect, 0.042);
    let sun_d = length(sun_v);
    let sun_ang = atan2(sun_v.y, sun_v.x);
    let ray_wave = 0.5 + 0.5 * sin(sun_ang * 10.0 + time * 0.22) * cos(sun_ang * 5.0 - time * 0.14);
    let ray_cone = smoothstep(-0.2, 0.5, sun_v.x) * smoothstep(-0.1, 0.3, sun_v.y);
    let ray_shimmer = pow(max(ray_wave, 0.0), 2.0) * (1.0 - smoothstep(0.08, 1.05, sun_d)) * ray_cone * 0.045;
    color = color + vec3<f32>(1.0, 0.98, 0.86) * ray_shimmer;

    // Subtle sunlit meadow breeze highlight wave.
    let in_meadow = smoothstep(hill_top + 0.008, hill_top + 0.032, uv.y);
    if (in_meadow > 0.001) {
        let breeze = smoothstep(0.25, 0.95, 0.5 + 0.5 * sin(uv.x * 10.5 - time * 0.72 + uv.y * 4.5));
        color = mix(color, color + vec3<f32>(0.16, 0.22, 0.03), in_meadow * breeze * 0.16);
    }

    // Layer 9: mirror-reflective iridescent 3D soap bubbles drifting BEHIND the frosted glass.
    // They used to float on top of the veil and punched through at full brightness right over
    // text; behind the frost they dim while crossing text zones and stay crisp near the
    // header/footer where there is no text.
    let bubbles = aero_bubbles(p, time, aspect);
    color = color * (1.0 - bubbles.a) + bubbles.rgb;

    // Layer 10: smart frosted glass readability veil keeping dark navy rows crisp. The frost
    // fades in gradually from the top edge through the header and back out toward the bottom
    // edge (wide ~150px smoothstep ramps) so there is no visible boundary line between
    // header/footer and content; general content sits at a uniform 0.60 (user-requested test
    // value). The old lower-left boost zone was removed: at uniform 0.60 it was fully clamped
    // away and its own ramps only produced boundary artifacts inside the fade regions.
    let in_content = smoothstep(0.0, 0.25, uv.y) * (1.0 - smoothstep(0.75, 1.0, uv.y));
    let veil_strength = 0.03 + in_content * 0.57;
    let glass_tint = mix(vec3<f32>(0.92, 0.985, 1.0), vec3<f32>(0.97, 0.995, 1.0), smoothstep(0.0, 1.0, uv.y));
    color = mix(color, glass_tint, clamp(veil_strength, 0.0, 0.60));

    // Classic glossy Windows Vista / 7 glass highlight arc along the header strip.
    let header_curve = 0.072 + 0.022 * sin(uv.x * 3.14159 - 0.35);
    let header_gloss = (1.0 - smoothstep(header_curve - 0.008, header_curve + 0.008, uv.y)) * (0.12 + 0.08 * (1.0 - uv.y * 8.0));
    color = mix(color, vec3<f32>(1.0, 1.0, 1.0), clamp(header_gloss, 0.0, 0.22));

    // Subtle crisp inner white glass rim around the card border.
    let rim_edge = max(
        1.0 - smoothstep(0.0, 0.004, min(uv.x, 1.0 - uv.x)),
        1.0 - smoothstep(0.0, 0.006, min(uv.y, 1.0 - uv.y)),
    );
    color = mix(color, vec3<f32>(1.0, 1.0, 1.0), rim_edge * 0.36);

    color = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
    return rune_from_srgb(vec4<f32>(color, 1.0));
}
