// Static panorama bake shader for Runecall's Frutiger Aero theme.
// Rune prepends the element-shader prelude (RuneShaderUniforms, RuneShaderIn, u_rune,
// rune_from_srgb), so this file only defines helpers plus fs_main.
//
// Rendered once offscreen to `src/aero_base.png` (`960x608`, 1x) via `--scene aero-base`.
// Contains layers 1-8 (sky, sunburst + god rays, cumulus clouds, distant mountains, glass
// skyline, arched bridge, mossy cliff, smooth base waterfall column, base turquoise water with
// reflection, diagonal painted meadow grass, all 6 sunlit boulders, 7 daisies, sculpted border
// tree trunk, 36-sprig leaf canopy, and leaf sunburst bloom). Animated caustics, sparkles,
// falling waterfall streaks, frosted veil, bubbles, header gloss, and inner rim are composited
// live in `src/aero_water.wgsl`.

fn aero_hash1(p: f32) -> f32 {
    var x = fract(p * 0.1031);
    x = x * (x + 33.33);
    x = x * (x + x);
    return fract(x);
}

fn aero_hash21(p_in: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p_in.x, p_in.y, p_in.x) * 0.1031);
    p3 = p3 + vec3<f32>(dot(p3, vec3<f32>(p3.y, p3.z, p3.x) + vec3<f32>(33.33)));
    return fract((p3.x + p3.y) * p3.z);
}

fn aero_vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = aero_hash21(i);
    let b = aero_hash21(i + vec2<f32>(1.0, 0.0));
    let c = aero_hash21(i + vec2<f32>(0.0, 1.0));
    let d = aero_hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn aero_fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var val = 0.0;
    var amp = 0.52;
    let rot_a = 0.80;
    let rot_b = 0.60;
    for (var i = 0u; i < 4u; i = i + 1u) {
        val = val + amp * aero_vnoise(p);
        let nx = rot_a * p.x - rot_b * p.y;
        let ny = rot_b * p.x + rot_a * p.y;
        p = vec2<f32>(nx, ny) * 2.07 + vec2<f32>(13.1, 7.7);
        amp = amp * 0.5;
    }
    return val;
}

fn aero_cloud_density(uv: vec2<f32>, time: f32) -> f32 {
    let drift = time * 0.0045;
    let q = vec2<f32>(uv.x * 3.4 - drift, uv.y * 5.6);
    let n = aero_fbm(q);
    let detail = aero_vnoise(q * 2.8 + vec2<f32>(3.4, -1.9));

    let e1 = length((uv - vec2<f32>(0.18, 0.30)) / vec2<f32>(0.18, 0.11));
    let e2 = length((uv - vec2<f32>(0.45, 0.23)) / vec2<f32>(0.22, 0.12));
    let e3 = length((uv - vec2<f32>(0.73, 0.21)) / vec2<f32>(0.24, 0.13));
    let e4 = length((uv - vec2<f32>(0.34, 0.42)) / vec2<f32>(0.20, 0.08));
    let e5 = length((uv - vec2<f32>(0.62, 0.38)) / vec2<f32>(0.22, 0.09));
    let e6 = length((uv - vec2<f32>(0.90, 0.33)) / vec2<f32>(0.20, 0.11));

    let env = max(
        max(
            max(1.0 - smoothstep(0.32, 1.12, e1), 1.0 - smoothstep(0.28, 1.10, e2)),
            1.0 - smoothstep(0.26, 1.10, e3),
        ),
        max(
            max(1.0 - smoothstep(0.34, 1.08, e4), 1.0 - smoothstep(0.30, 1.08, e5)),
            1.0 - smoothstep(0.32, 1.10, e6),
        ),
    );
    let raw = env * 0.96 + n * 0.62 + detail * 0.20 - 0.78;
    return smoothstep(0.0, 0.28, raw);
}

// Sweeping diagonal left bank sloping down into the lower-right foreground.
fn aero_hill_y(x: f32) -> f32 {
    let s = clamp(x / 0.62, 0.0, 1.0);
    let slope = 0.295 * pow(max(1.0 - s, 0.0), 1.85);
    let right_rise = 0.024 * exp(-pow(abs((x - 1.0) / 0.22), 2.0));
    let undul = 0.008 * sin(x * 7.2 + 0.5) + 0.004 * sin(x * 16.5 - 1.2);
    return 0.924 - slope - right_rise + undul;
}

// Single sculpted skyscraper silhouette returning (mask, u_across_01, v_height_01).
fn aero_building(
    uv: vec2<f32>,
    cx: f32,
    base_half_w: f32,
    taper: f32,
    top_y: f32,
    base_y: f32,
    slant: f32,
    rounded_top: f32,
) -> vec3<f32> {
    let h = max(base_y - top_y, 0.001);
    let v = clamp((base_y - uv.y) / h, 0.0, 1.0);
    let crown_offset = slant * (uv.x - cx) * 0.65;
    let half_w = max(base_half_w * (1.0 - taper * v), 0.002);
    let dx = abs(uv.x - cx);
    let side = 1.0 - smoothstep(half_w - 0.0015, half_w + 0.0015, dx);

    let arch = rounded_top * sqrt(max(0.0, 1.0 - min(1.0, (dx / half_w) * (dx / half_w)))) * half_w * 0.65;
    let eff_top = top_y + crown_offset - arch;
    let top_m = smoothstep(eff_top - 0.0018, eff_top + 0.0018, uv.y);
    let bot_m = 1.0 - smoothstep(base_y - 0.002, base_y + 0.002, uv.y);
    let u = clamp((uv.x - (cx - half_w)) / max(2.0 * half_w, 0.001), 0.0, 1.0);
    return vec3<f32>(side * top_m * bot_m, u, v);
}

fn aero_shade_glass_tower(
    uv: vec2<f32>,
    hit: vec3<f32>,
    sun_tint: f32,
    haze_amt: f32,
    horizon_col: vec3<f32>,
) -> vec3<f32> {
    let u = hit.y;
    let v = hit.z;
    let left_lit = pow(max(1.0 - u, 0.0001), 1.65);
    let right_shade = smoothstep(0.40, 0.96, u);
    let sun_col = vec3<f32>(0.97, 0.995, 1.0);
    let mid_col = vec3<f32>(0.36, 0.72, 0.92);
    let shade_col = vec3<f32>(0.16, 0.45, 0.70);
    var rgb = mix(mid_col, sun_col, left_lit * (0.76 + 0.20 * sun_tint));
    rgb = mix(rgb, shade_col, right_shade * 0.68);

    let floors = smoothstep(0.58, 0.95, abs(sin(uv.y * 420.0)));
    let mullions = smoothstep(0.84, 0.98, abs(sin(u * 24.0)));
    rgb = rgb - vec3<f32>(0.08, 0.06, 0.04) * floors * 0.48;
    rgb = rgb - vec3<f32>(0.05, 0.04, 0.02) * mullions * 0.36;

    let streak = 1.0 - smoothstep(0.0, 0.18, abs((u - 0.30) + (v - 0.55) * 0.42));
    rgb = mix(rgb, vec3<f32>(0.98, 1.0, 1.0), streak * 0.34);

    let edge_glint = 1.0 - smoothstep(0.0, 0.085, u);
    rgb = mix(rgb, vec3<f32>(1.0, 1.0, 0.98), edge_glint * 0.56);

    let base_mist = pow(max(1.0 - v, 0.0001), 2.3) * 0.50;
    rgb = mix(rgb, horizon_col, clamp(base_mist + haze_amt, 0.0, 0.85));
    return rgb;
}

fn aero_skyline_and_bridge(
    uv: vec2<f32>,
    horizon: f32,
    horizon_col: vec3<f32>,
) -> vec4<f32> {
    var rgb = vec3<f32>(0.0);
    var alpha = 0.0;

    let far1 = aero_building(uv, 0.388, 0.009, 0.12, 0.448, horizon, 0.0, 0.0);
    if (far1.x > 0.001) {
        let c = aero_shade_glass_tower(uv, far1, 0.5, 0.46, horizon_col);
        rgb = mix(rgb, c, far1.x);
        alpha = max(alpha, far1.x * 0.72);
    }
    let far2 = aero_building(uv, 0.415, 0.007, 0.18, 0.422, horizon, -0.4, 0.0);
    if (far2.x > 0.001) {
        let c = aero_shade_glass_tower(uv, far2, 0.6, 0.40, horizon_col);
        rgb = mix(rgb, c, far2.x);
        alpha = max(alpha, far2.x * 0.78);
    }
    let far3 = aero_building(uv, 0.442, 0.011, 0.08, 0.462, horizon, 0.2, 0.4);
    if (far3.x > 0.001) {
        let c = aero_shade_glass_tower(uv, far3, 0.5, 0.42, horizon_col);
        rgb = mix(rgb, c, far3.x);
        alpha = max(alpha, far3.x * 0.78);
    }

    let hero1 = aero_building(uv, 0.492, 0.015, 0.26, 0.232, horizon, 0.85, 0.5);
    if (hero1.x > 0.001) {
        let c = aero_shade_glass_tower(uv, hero1, 1.0, 0.12, horizon_col);
        rgb = mix(rgb, c, hero1.x);
        alpha = max(alpha, hero1.x * 0.96);
    }
    let spire1 = aero_building(uv, 0.491, 0.0016, 0.45, 0.194, 0.238, 0.0, 0.0);
    if (spire1.x > 0.001) {
        rgb = mix(rgb, vec3<f32>(0.90, 0.97, 1.0), spire1.x);
        alpha = max(alpha, spire1.x * 0.88);
    }

    let mid1 = aero_building(uv, 0.535, 0.013, 0.08, 0.365, horizon, -0.55, 0.0);
    if (mid1.x > 0.001) {
        let c = aero_shade_glass_tower(uv, mid1, 0.8, 0.22, horizon_col);
        rgb = mix(rgb, c, mid1.x);
        alpha = max(alpha, mid1.x * 0.92);
    }

    let hero2 = aero_building(uv, 0.602, 0.012, 0.14, 0.268, horizon, 0.0, 0.9);
    if (hero2.x > 0.001) {
        let c = aero_shade_glass_tower(uv, hero2, 0.95, 0.16, horizon_col);
        rgb = mix(rgb, c, hero2.x);
        alpha = max(alpha, hero2.x * 0.94);
    }

    let dome_p = (uv - vec2<f32>(0.602, horizon - 0.004)) / vec2<f32>(0.046, 0.062);
    let dome_d = length(dome_p);
    let dome_mask = (1.0 - smoothstep(0.95, 1.01, dome_d)) * step(uv.y, horizon + 0.002);
    if (dome_mask > 0.001) {
        let dome_rib = smoothstep(0.75, 0.96, abs(sin(dome_p.x * 16.0)));
        let dome_col = mix(
            vec3<f32>(0.28, 0.66, 0.88),
            vec3<f32>(0.97, 0.995, 1.0),
            clamp(1.0 - dome_d * 0.62 - dome_p.x * 0.36 + dome_rib * 0.14, 0.0, 1.0),
        );
        rgb = mix(rgb, mix(dome_col, horizon_col, 0.18), dome_mask);
        alpha = max(alpha, dome_mask * 0.94);
    }

    let cyl = aero_building(uv, 0.708, 0.021, 0.03, 0.252, horizon - 0.02, 0.0, 0.55);
    if (cyl.x > 0.001) {
        var c = aero_shade_glass_tower(uv, cyl, 0.92, 0.10, horizon_col);
        let ring = smoothstep(0.84, 0.96, abs(sin(cyl.z * 28.0)));
        c = mix(c, vec3<f32>(0.92, 0.98, 1.0), ring * 0.24 * smoothstep(0.6, 0.95, cyl.z));
        rgb = mix(rgb, c, cyl.x);
        alpha = max(alpha, cyl.x * 0.96);
    }

    let east1 = aero_building(uv, 0.865, 0.018, 0.08, 0.285, horizon, 0.35, 0.6);
    if (east1.x > 0.001) {
        let c = aero_shade_glass_tower(uv, east1, 0.85, 0.22, horizon_col);
        rgb = mix(rgb, c, east1.x);
        alpha = max(alpha, east1.x * 0.88);
    }

    let isl_p = (uv - vec2<f32>(0.445, horizon + 0.008)) / vec2<f32>(0.036, 0.019);
    let isl_m = (1.0 - smoothstep(0.84, 1.04, length(isl_p))) * step(uv.y, horizon + 0.013);
    if (isl_m > 0.001) {
        let isl_col = mix(vec3<f32>(0.14, 0.38, 0.14), vec3<f32>(0.42, 0.72, 0.20), clamp(1.0 - isl_p.y * 0.8 - isl_p.x * 0.3, 0.0, 1.0));
        rgb = mix(rgb, mix(isl_col, horizon_col, 0.18), isl_m);
        alpha = max(alpha, isl_m * 0.94);
    }
    let tree_p = (uv - vec2<f32>(0.443, horizon - 0.014)) / vec2<f32>(0.020, 0.015);
    let tree_m = 1.0 - smoothstep(0.75, 1.02, length(tree_p) - 0.12 * aero_vnoise(uv * 110.0));
    if (tree_m > 0.001) {
        let tree_col = mix(vec3<f32>(0.14, 0.44, 0.14), vec3<f32>(0.54, 0.84, 0.22), clamp(0.5 - tree_p.y * 0.5 - tree_p.x * 0.35, 0.0, 1.0));
        rgb = mix(rgb, mix(tree_col, horizon_col, 0.14), tree_m);
        alpha = max(alpha, tree_m * 0.92);
    }

    let cliff_top = horizon - 0.072 + 0.014 * sin(uv.x * 26.0) + 0.015 * aero_fbm(uv * vec2<f32>(20.0, 14.0));
    let cliff_left = 0.605 + 0.036 * (1.0 - smoothstep(horizon - 0.075, horizon + 0.025, uv.y)) - 0.014 * aero_vnoise(uv * 38.0);
    let cliff_right = 0.768 - 0.018 * (1.0 - smoothstep(horizon - 0.075, horizon + 0.025, uv.y)) + 0.014 * aero_vnoise(uv * 32.0 + 4.0);
    let cliff_m = smoothstep(cliff_left - 0.007, cliff_left + 0.007, uv.x)
        * (1.0 - smoothstep(cliff_right - 0.009, cliff_right + 0.009, uv.x))
        * smoothstep(cliff_top - 0.008, cliff_top + 0.008, uv.y)
        * (1.0 - smoothstep(horizon + 0.018, horizon + 0.032, uv.y));
    if (cliff_m > 0.001) {
        let rock_n = aero_fbm(uv * vec2<f32>(42.0, 30.0));
        let rock_col = mix(vec3<f32>(0.14, 0.22, 0.20), vec3<f32>(0.42, 0.45, 0.36), rock_n);
        let moss = (1.0 - smoothstep(0.004, 0.034, abs(uv.y - cliff_top))) * (0.60 + 0.40 * rock_n);
        let cliff_rgb = mix(rock_col, vec3<f32>(0.28, 0.66, 0.16), clamp(moss * 1.25, 0.0, 1.0));
        rgb = mix(rgb, cliff_rgb, cliff_m);
        alpha = max(alpha, cliff_m * 0.98);
    }

    let bspan = clamp((uv.x - 0.36) / 0.48, 0.0, 1.0);
    let deck_y = horizon - 0.005 - 0.092 * pow(bspan, 1.32) - 0.016 * sin(bspan * 3.14159);
    let in_bridge = smoothstep(0.36, 0.39, uv.x) * (1.0 - smoothstep(0.95, 0.99, uv.x));
    let deck_h = mix(0.0042, 0.0098, bspan);
    let deck_m = (1.0 - smoothstep(deck_h - 0.002, deck_h + 0.002, abs(uv.y - deck_y))) * in_bridge;
    let glass_arch = (1.0 - smoothstep(0.002, 0.013, abs(uv.y - (deck_y - 0.011))))
        * smoothstep(0.58, 0.65, uv.x) * (1.0 - smoothstep(0.84, 0.90, uv.x));

    let pier1 = aero_building(uv, 0.478, 0.0036, 0.0, horizon - 0.018, horizon + 0.014, 0.0, 0.0).x;
    let pier2 = aero_building(uv, 0.542, 0.0044, 0.0, horizon - 0.036, horizon + 0.016, 0.0, 0.0).x;
    let pier3 = aero_building(uv, 0.592, 0.0050, 0.0, horizon - 0.056, horizon + 0.018, 0.0, 0.0).x;
    let piers = clamp(max(pier1, max(pier2, pier3)), 0.0, 1.0);

    if (piers > 0.001) {
        let p_col = mix(vec3<f32>(0.36, 0.56, 0.70), vec3<f32>(0.90, 0.96, 1.0), 0.54);
        rgb = mix(rgb, p_col, piers);
        alpha = max(alpha, piers * 0.96);
    }
    if (glass_arch > 0.001) {
        rgb = mix(rgb, vec3<f32>(0.58, 0.91, 1.0), glass_arch * 0.80);
        alpha = max(alpha, glass_arch * 0.74);
    }
    if (deck_m > 0.001) {
        let lit_deck = 1.0 - smoothstep(deck_y - deck_h, deck_y + deck_h, uv.y);
        let deck_col = mix(vec3<f32>(0.26, 0.48, 0.64), vec3<f32>(0.99, 0.995, 1.0), lit_deck);
        rgb = mix(rgb, deck_col, deck_m);
        alpha = max(alpha, deck_m * 0.98);
    }

    // Smooth aqua-white base waterfall column (animated foam streaks are overlaid live).
    let wf_cx = 0.665;
    let wf_w = 0.020 + 0.009 * smoothstep(horizon - 0.068, horizon + 0.022, uv.y);
    let wf_mask = (1.0 - smoothstep(wf_w * 0.48, wf_w, abs(uv.x - wf_cx)))
        * smoothstep(horizon - 0.064, horizon - 0.052, uv.y)
        * (1.0 - smoothstep(horizon + 0.015, horizon + 0.032, uv.y));
    if (wf_mask > 0.001) {
        let wf_col = mix(vec3<f32>(0.76, 0.95, 1.0), vec3<f32>(0.93, 0.99, 1.0), 0.55);
        rgb = mix(rgb, wf_col, wf_mask * 0.98);
        alpha = max(alpha, wf_mask * 0.98);
    }

    return vec4<f32>(rgb, alpha);
}

// Porter-Duff "over" blend in premultiplied RGBA.
fn aero_over(dst: vec4<f32>, src_rgb: vec3<f32>, src_a: f32) -> vec4<f32> {
    let a = clamp(src_a, 0.0, 1.0);
    return vec4<f32>(src_rgb * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

// Sculpted gnarled border tree trunk, root buttresses, and arching upper boughs/twigs.
fn aero_tree_trunk(uv: vec2<f32>) -> vec4<f32> {
    if (uv.x > 0.34 || uv.y > 0.72) {
        return vec4<f32>(0.0);
    }

    let h_t = clamp((0.67 - uv.y) / 0.67, 0.0, 1.0);
    let curve_x = 0.008 + 0.022 * pow(h_t, 1.55) + 0.005 * sin(uv.y * 12.0 + 0.6) + 0.002 * sin(uv.y * 29.0);
    let root_flare = 0.026 * exp(-pow(abs((uv.y - 0.66) / 0.095), 2.0));
    let crown_flare = 0.012 * exp(-pow(abs((uv.y - 0.08) / 0.09), 2.0));
    let half_w = 0.018 + root_flare + crown_flare + 0.003 * sin(uv.y * 19.0);
    let dx = uv.x - curve_x;
    let trunk_m = (1.0 - smoothstep(half_w - 0.0025, half_w + 0.0025, abs(dx)))
        * (1.0 - smoothstep(0.655, 0.695, uv.y));

    let root_t = clamp((uv.x - 0.012) / 0.068, 0.0, 1.0);
    let root_y = 0.615 + 0.065 * pow(root_t, 0.80);
    let root_w = mix(0.014, 0.003, root_t);
    let root_m = (1.0 - smoothstep(root_w - 0.002, root_w + 0.002, abs(uv.y - root_y)))
        * smoothstep(0.005, 0.022, uv.x)
        * (1.0 - smoothstep(0.062, 0.082, uv.x));

    let b1_t = clamp((uv.x - 0.022) / 0.27, 0.0, 1.0);
    let b1_y = 0.118 - 0.105 * pow(b1_t, 0.72) + 0.007 * sin(b1_t * 10.5 + 0.3);
    let b1_w = mix(0.015, 0.0022, pow(b1_t, 0.85));
    let b1_m = (1.0 - smoothstep(b1_w - 0.002, b1_w + 0.002, abs(uv.y - b1_y)))
        * smoothstep(0.012, 0.032, uv.x)
        * (1.0 - smoothstep(0.24, 0.295, uv.x));

    let b2_t = clamp((uv.x - 0.024) / 0.16, 0.0, 1.0);
    let b2_y = 0.165 - 0.055 * pow(b2_t, 0.80) + 0.005 * sin(b2_t * 13.0);
    let b2_w = mix(0.009, 0.0016, b2_t);
    let b2_m = (1.0 - smoothstep(b2_w - 0.0018, b2_w + 0.0018, abs(uv.y - b2_y)))
        * smoothstep(0.014, 0.030, uv.x)
        * (1.0 - smoothstep(0.145, 0.185, uv.x));

    let b3_t = clamp((uv.x - 0.11) / 0.14, 0.0, 1.0);
    let b3_y = 0.062 + 0.028 * pow(b3_t, 0.90) - 0.005 * sin(b3_t * 9.0);
    let b3_w = mix(0.0042, 0.0012, b3_t);
    let b3_m = (1.0 - smoothstep(b3_w - 0.0015, b3_w + 0.0015, abs(uv.y - b3_y)))
        * smoothstep(0.10, 0.12, uv.x)
        * (1.0 - smoothstep(0.22, 0.255, uv.x));

    let mask = max(max(trunk_m, root_m), max(b1_m, max(b2_m, b3_m)));
    if (mask <= 0.001) {
        return vec4<f32>(0.0);
    }

    let u_cyl = clamp(dx / max(half_w, 0.001), -1.0, 1.0);
    let warp = sin(uv.y * 26.0 + uv.x * 45.0) * 0.9;
    let ridge_n = aero_fbm(vec2<f32>(uv.x * 195.0 + warp, uv.y * 26.0));
    let ridge = 1.0 - abs(ridge_n * 2.0 - 1.0);
    let fine_bark = aero_vnoise(vec2<f32>(uv.x * 360.0, uv.y * 72.0));

    let bark_crevice = vec3<f32>(0.09, 0.065, 0.045);
    let bark_mid = vec3<f32>(0.27, 0.21, 0.145);
    let bark_sun = vec3<f32>(0.58, 0.50, 0.36);
    let bark_rim = vec3<f32>(0.84, 0.78, 0.58);

    let lit_side = smoothstep(-0.35, 0.85, u_cyl);
    let sun_rim = smoothstep(0.55, 0.98, u_cyl) * (1.0 - smoothstep(0.45, 0.66, uv.y) * 0.55);
    var rgb = mix(bark_crevice, bark_mid, smoothstep(0.22, 0.82, ridge));
    rgb = mix(rgb, bark_sun, lit_side * (0.45 + 0.35 * fine_bark));
    rgb = mix(rgb, bark_rim, sun_rim * 0.42);
    let is_branch = step(trunk_m + 0.05, max(b1_m, max(b2_m, b3_m)));
    rgb = mix(rgb, mix(bark_mid, bark_sun, 0.52), is_branch * 0.35);

    let moss = smoothstep(0.46, 0.65, uv.y) * smoothstep(0.32, 0.74, ridge_n) * (1.0 - lit_side * 0.35);
    rgb = mix(rgb, vec3<f32>(0.18, 0.46, 0.08), moss * 0.68);
    let top_ao = 1.0 - smoothstep(0.06, 0.24, uv.y);
    rgb = rgb * (1.0 - top_ao * 0.24);

    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), mask * 0.96);
}

// Dainty botanical pointed leaf with midrib vein and glossy sheen.
fn aero_single_leaf(
    p: vec2<f32>,
    origin: vec2<f32>,
    angle: f32,
    len: f32,
    width: f32,
    shade: f32,
) -> vec4<f32> {
    let d = p - origin;
    if (abs(d.x) > len * 1.15 || abs(d.y) > len * 1.15) {
        return vec4<f32>(0.0);
    }
    let ca = cos(angle);
    let sa = sin(angle);
    let lx = ca * d.x + sa * d.y;
    let ly = -sa * d.x + ca * d.y;
    let t = clamp(lx / max(len, 0.001), 0.0, 1.0);
    let profile = sin(pow(t, 0.82) * 3.14159) * width;
    let in_len = step(0.0, lx) * step(lx, len);
    let mask = (1.0 - smoothstep(profile - 0.0022, profile + 0.0022, abs(ly))) * in_len;
    if (mask <= 0.001) {
        return vec4<f32>(0.0);
    }
    let vein = 1.0 - smoothstep(0.0, width * 0.09, abs(ly));
    let gloss = (1.0 - smoothstep(0.0, 0.48, abs(ly / max(profile, 0.001) + 0.34))) * (1.0 - t * 0.32);
    let dark_leaf = vec3<f32>(0.05, 0.30, 0.04);
    let mid_leaf = vec3<f32>(0.24, 0.64, 0.08);
    let sun_leaf = vec3<f32>(0.68, 0.94, 0.18);
    var base_col = mix(dark_leaf, mid_leaf, smoothstep(0.0, 0.55, shade));
    base_col = mix(base_col, sun_leaf, smoothstep(0.45, 1.0, shade * 0.72 + t * 0.36));
    var rgb = mix(base_col, vec3<f32>(0.84, 0.99, 0.36), vein * 0.36);
    rgb = mix(rgb, vec3<f32>(0.98, 1.0, 0.88), gloss * 0.28);
    return vec4<f32>(rgb, mask * 0.95);
}

// Evaluates a 3-leaf botanical twig spray radiating from `origin` at `base_angle`.
fn aero_leaf_sprig(
    acc_in: vec4<f32>,
    p: vec2<f32>,
    origin: vec2<f32>,
    base_angle: f32,
    scale: f32,
    shade: f32,
) -> vec4<f32> {
    if (length(p - origin) > scale * 1.45) {
        return acc_in;
    }
    var acc = acc_in;
    let l1 = aero_single_leaf(p, origin, base_angle - 0.56, scale * 0.88, scale * 0.34, shade * 0.86);
    let l2 = aero_single_leaf(p, origin, base_angle + 0.52, scale * 0.86, scale * 0.33, shade * 0.94);
    let tip_o = origin + vec2<f32>(cos(base_angle), sin(base_angle)) * scale * 0.16;
    let l3 = aero_single_leaf(p, tip_o, base_angle, scale * 1.04, scale * 0.36, min(shade + 0.16, 1.0));
    acc = aero_over(acc, l1.rgb, l1.a);
    acc = aero_over(acc, l2.rgb, l2.a);
    acc = aero_over(acc, l3.rgb, l3.a);
    return acc;
}

// Deciduous tree canopy made of 36 overlapping 3-leaf botanical sprigs across three depth layers.
fn aero_corner_leaves(p: vec2<f32>, time: f32) -> vec4<f32> {
    if (p.x > 0.62 || p.y > 0.30) {
        return vec4<f32>(0.0);
    }
    let sway = sin(time * 0.65) * 0.024;
    let sway2 = cos(time * 0.52) * 0.020;
    var acc = vec4<f32>(0.0);

    for (var i = 0u; i < 36u; i = i + 1u) {
        let fi = f32(i);
        let layer = floor(fi / 12.0);
        let idx = fi - layer * 12.0;
        let frac_x = idx / 11.0;

        let h1 = aero_hash1(fi * 3.17 + 1.4);
        let h2 = aero_hash1(fi * 5.71 + 4.9);
        let h3 = aero_hash1(fi * 8.23 + 2.1);

        let x = -0.015 + frac_x * 0.49 + (h1 - 0.5) * 0.045;
        let max_y = 0.215 * pow(max(1.0 - frac_x, 0.0), 1.35) + 0.022;
        let y = -0.014 + h2 * max_y;

        let base_ang = mix(0.10, 0.96, h3) + select(sway, sway2, (i & 1u) != 0u);
        let scale = mix(0.068, 0.046, layer * 0.5) * (0.86 + 0.28 * h1) * (1.0 - frac_x * 0.22);

        let base_shade = select(select(0.16, 0.54, layer > 0.5), 0.88, layer > 1.5);
        let shade = clamp(base_shade + frac_x * 0.14 + (h2 - 0.5) * 0.12, 0.08, 0.98);

        acc = aero_leaf_sprig(acc, p, vec2<f32>(x, y), base_ang, scale, shade);
    }

    return acc;
}

// Sculpted sunlit boulder with ridged rock facets, cool sky shadows, warm highlights, and moss.
fn aero_single_boulder(
    uv: vec2<f32>,
    p: vec2<f32>,
    center: vec2<f32>,
    size: vec2<f32>,
    seed: f32,
    wet_water_y: f32,
    moss_boost: f32,
) -> vec4<f32> {
    let q = p - center;
    let rough_check = length(q / (size * 1.40));
    if (rough_check > 1.0) {
        return vec4<f32>(0.0);
    }

    let n_pos = q * 22.0 + vec2<f32>(seed * 7.3, seed * 3.1);
    let bump0 = aero_fbm(n_pos);
    let bump_x = aero_fbm(n_pos + vec2<f32>(0.024, 0.0));
    let bump_y = aero_fbm(n_pos + vec2<f32>(0.0, 0.024));
    let strata = aero_vnoise(vec2<f32>(n_pos.x * 1.6, n_pos.y * 3.8));

    let shaped_q = vec2<f32>(q.x, select(q.y * 0.94, q.y * 1.28, q.y > 0.0));
    let d_norm = length(shaped_q / size) - (bump0 - 0.5) * 0.36;
    let mask = 1.0 - smoothstep(0.92, 1.01, d_norm);
    if (mask <= 0.001) {
        return vec4<f32>(0.0);
    }

    let base_n = vec3<f32>(
        shaped_q.x / max(size.x, 0.001),
        shaped_q.y / max(size.y, 0.001),
        sqrt(max(0.0, 1.0 - min(d_norm * d_norm, 0.98))),
    );
    let bump_n = vec3<f32>((bump0 - bump_x) * 15.5, (bump0 - bump_y) * 15.5, 0.0);
    let n = normalize(base_n + bump_n);

    let sun_dir = normalize(vec3<f32>(-0.56, -0.62, 0.55));
    let ndl = clamp(dot(n, sun_dir), 0.0, 1.0);
    let crack = 1.0 - smoothstep(0.0, 0.052, abs(bump0 - 0.49));

    let rock_lit = vec3<f32>(0.88, 0.84, 0.75);
    let rock_mid = vec3<f32>(0.47, 0.48, 0.44);
    let rock_shadow = vec3<f32>(0.16, 0.24, 0.27);

    var rgb = mix(rock_shadow, rock_mid, smoothstep(0.04, 0.46, ndl));
    rgb = mix(rgb, rock_lit, smoothstep(0.42, 0.94, ndl));
    rgb = rgb * (0.90 + 0.20 * strata);
    rgb = rgb * (1.0 - crack * 0.46);

    let moss_m = smoothstep(0.22, 0.72, -n.y) * smoothstep(0.42, 0.68, bump0) * (0.50 + 0.35 * moss_boost);
    rgb = mix(rgb, vec3<f32>(0.22, 0.54, 0.10), clamp(moss_m, 0.0, 0.82));

    let wet = smoothstep(wet_water_y - 0.014, wet_water_y + 0.008, uv.y);
    rgb = mix(rgb, rgb * vec3<f32>(0.48, 0.60, 0.66), wet * 0.74);
    rgb = rgb + vec3<f32>(0.14, 0.36, 0.42) * wet * smoothstep(0.15, 0.85, n.y) * 0.35;

    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), mask * 0.98);
}

// Painted-on perspective meadow grass plane (no 3D pop-out blades).
fn aero_grass_layer(uv: vec2<f32>, hill_top: f32, time: f32) -> vec3<f32> {
    let depth_t = clamp((uv.y - hill_top) / max(1.0 - hill_top, 0.001), 0.0, 1.0);

    let persp = 1.0 / (0.32 + depth_t * 1.15);
    let gx = (uv.x - 0.28) * persp;
    let gz = persp * 1.35;

    let wind_wave = sin(uv.x * 10.5 - time * 0.68 + uv.y * 4.5) * 0.5 + 0.5;

    let mp = vec2<f32>(uv.x * 8.5, uv.y * 12.0);
    let h0 = aero_fbm(mp);
    let hx = aero_fbm(mp + vec2<f32>(0.022, 0.0));
    let hy = aero_fbm(mp + vec2<f32>(0.0, 0.022));
    let mound_n = normalize(vec3<f32>((h0 - hx) * 8.5, (h0 - hy) * 8.5, 1.0));
    let sun_dir = normalize(vec3<f32>(-0.58, -0.58, 0.57));
    let mound_lit = clamp(dot(mound_n, sun_dir) * 0.72 + 0.38, 0.0, 1.0);

    let meadow_patches = aero_fbm(vec2<f32>(gx * 4.5 + 2.1, gz * 3.8));
    let fine_nap = aero_fbm(vec2<f32>(gx * 24.0 + sin(gz * 5.5) * 0.4, gz * 11.5));
    let rg1 = vec2<f32>(gx * 0.85 + gz * 0.52, -gx * 0.52 + gz * 0.85);
    let rg2 = vec2<f32>(gx * 0.90 - gz * 0.44, gx * 0.44 + gz * 0.90);
    let crisp_grain = aero_vnoise(vec2<f32>(rg1.x * 78.0, rg1.y * 30.0));
    let micro_dew = aero_vnoise(vec2<f32>(rg2.x * 138.0, rg2.y * 54.0));

    let nap_ridge = 1.0 - abs(fine_nap * 2.0 - 1.0);
    let sunlit_tips = smoothstep(0.60, 0.88, crisp_grain * 0.55 + micro_dew * 0.45) * smoothstep(0.30, 0.80, nap_ridge);

    let sunlit_lime = vec3<f32>(0.62, 0.90, 0.14);
    let vibrant_green = vec3<f32>(0.24, 0.65, 0.07);
    let deep_emerald = vec3<f32>(0.05, 0.30, 0.04);

    var rgb = mix(sunlit_lime, vibrant_green, smoothstep(0.0, 0.42, depth_t));
    rgb = mix(rgb, deep_emerald, smoothstep(0.38, 1.0, depth_t));

    let patch_warm = smoothstep(0.32, 0.78, meadow_patches);
    rgb = mix(rgb * vec3<f32>(0.80, 0.90, 0.88), rgb * vec3<f32>(1.18, 1.14, 0.78), patch_warm);
    rgb = rgb * (0.72 + 0.44 * mound_lit);
    rgb = rgb * (0.76 + 0.38 * (nap_ridge * 0.60 + crisp_grain * 0.40));

    let sun_exposure = 0.68 + 0.35 * (1.0 - uv.x);
    rgb = mix(
        rgb,
        vec3<f32>(0.88, 1.0, 0.32),
        sunlit_tips * (0.20 + 0.26 * (1.0 - depth_t)) * sun_exposure * (0.85 + 0.28 * wind_wave),
    );

    let tree_shadow_env = (1.0 - smoothstep(0.05, 0.26, uv.x)) * (1.0 - smoothstep(0.74, 0.92, uv.y));
    let dapple = smoothstep(0.36, 0.68, aero_fbm(vec2<f32>(uv.x * 24.0 + sin(time * 0.4) * 0.15, uv.y * 28.0)));
    let canopy_shade = tree_shadow_env * (0.35 + 0.65 * (1.0 - dapple));
    rgb = mix(rgb, rgb * vec3<f32>(0.42, 0.64, 0.56), canopy_shade * 0.55);

    let crest_bloom = (1.0 - smoothstep(0.012, 0.055, uv.y - hill_top)) * smoothstep(0.0, 0.010, uv.y - hill_top);
    rgb = mix(rgb, vec3<f32>(0.78, 0.97, 0.24), crest_bloom * 0.34 * (1.0 - canopy_shade * 0.6));
    let wet_edge = 1.0 - smoothstep(0.0, 0.0085, uv.y - hill_top);
    rgb = mix(rgb, vec3<f32>(0.10, 0.34, 0.14), wet_edge * 0.42);

    return clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

// Crisp small white-and-gold daisy nestled right onto the velvety turf plane.
fn aero_daisy(p: vec2<f32>, center: vec2<f32>, radius: f32, tilt: f32, scale_y: f32) -> vec4<f32> {
    let q = p - center;
    let local = vec2<f32>(q.x / max(radius, 0.001), q.y / max(radius * scale_y, 0.001));
    let r = length(local);
    if (r > 1.42) {
        return vec4<f32>(0.0);
    }
    let ang = atan2(local.y, local.x) + tilt;
    let petal_n = 11.0;
    let petal_wave = 0.5 + 0.5 * cos(ang * petal_n);
    let petal_len = 0.52 + 0.52 * pow(petal_wave, 0.62);
    let petals = 1.0 - smoothstep(petal_len - 0.09, petal_len + 0.05, r);
    let petal_groove = 1.0 - smoothstep(0.10, 0.48, petal_wave);
    let shadow_d = length(local - vec2<f32>(0.10, 0.22));
    let shadow_m = (1.0 - smoothstep(petal_len - 0.12, petal_len + 0.26, shadow_d)) * 0.42;

    let center_d = length(local - vec2<f32>(0.0, -0.06));
    let core = 1.0 - smoothstep(0.24, 0.35, center_d);
    let core_hi = 1.0 - smoothstep(0.0, 0.22, length(local - vec2<f32>(-0.09, -0.15)));
    let pollen = 0.88 + 0.12 * aero_vnoise(local * 26.0);

    let petal_rgb = mix(
        vec3<f32>(0.78, 0.90, 0.84),
        vec3<f32>(1.0, 0.995, 0.96),
        clamp(0.62 - petal_groove * 0.34 - local.y * 0.22 - local.x * 0.10, 0.0, 1.0),
    );
    let core_rgb = mix(
        vec3<f32>(0.90, 0.50, 0.02),
        vec3<f32>(1.0, 0.92, 0.28),
        clamp(0.42 + core_hi * 0.68 - local.y * 0.35, 0.0, 1.0),
    ) * pollen;

    let rgb = mix(petal_rgb, core_rgb, core);
    let flower_a = max(petals * 0.98, core);
    let alpha = clamp(max(flower_a, shadow_m * 0.48), 0.0, 1.0);
    let final_rgb = select(vec3<f32>(0.04, 0.18, 0.02), rgb, flower_a > 0.06);
    return vec4<f32>(final_rgb * alpha, alpha);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let time = 0.0;
    let aspect = max(u_rune.size.x / max(u_rune.size.y, 1.0), 0.1);
    let p = vec2<f32>(uv.x * aspect, uv.y);
    let horizon = 0.568;

    // 1. Vibrant Frutiger Aero cerulean-to-aqua sky gradient.
    let sky_t = clamp(uv.y / max(horizon, 0.001), 0.0, 1.0);
    let sky_top = mix(vec3<f32>(0.12, 0.62, 0.97), vec3<f32>(0.05, 0.45, 0.92), smoothstep(0.0, 0.85, uv.x));
    let sky_mid = vec3<f32>(0.26, 0.76, 0.99);
    let horizon_col = vec3<f32>(0.80, 0.96, 1.0);
    var color = mix(sky_top, sky_mid, smoothstep(0.0, 0.58, sky_t));
    color = mix(color, horizon_col, smoothstep(0.45, 1.0, sky_t));

    // 2. Upper-left sunburst with soft diagonal god rays filtering past the canopy.
    let sun_pos = vec2<f32>(0.115 * aspect, 0.042);
    let sun_v = p - sun_pos;
    let sun_d = length(sun_v);
    let sun_ang = atan2(sun_v.y, sun_v.x);
    let rays_raw = 0.5 + 0.5 * sin(sun_ang * 10.0) * cos(sun_ang * 5.0);
    let rays_cone = smoothstep(-0.2, 0.5, sun_v.x) * smoothstep(-0.1, 0.3, sun_v.y);
    let god_rays = pow(max(rays_raw, 0.0), 1.65) * (1.0 - smoothstep(0.08, 1.15, sun_d)) * rays_cone * 0.22;
    color = color + vec3<f32>(1.0, 0.98, 0.86) * god_rays;

    let sun_halo = 1.0 - smoothstep(0.0, 0.48, sun_d);
    color = mix(color, vec3<f32>(1.0, 0.98, 0.88), sun_halo * sun_halo * 0.48);
    let sun_core = 1.0 - smoothstep(0.0, 0.095, sun_d);
    color = mix(color, vec3<f32>(1.0, 1.0, 0.97), sun_core * 0.90);

    // 3. Billowing sunlit FBM cumulus clouds.
    let cloud_mask = aero_cloud_density(uv, time);
    if (cloud_mask > 0.002) {
        let light_offset = vec2<f32>(-0.026, -0.024);
        let cloud_lit = aero_cloud_density(uv + light_offset, time);
        let shade = clamp(0.56 + (cloud_mask - cloud_lit) * 0.90 + (1.0 - uv.y * 1.5) * 0.22, 0.0, 1.0);
        let cloud_rgb = mix(vec3<f32>(0.60, 0.82, 0.97), vec3<f32>(1.0, 0.995, 0.97), shade);
        let horizon_fade = 1.0 - smoothstep(horizon - 0.09, horizon + 0.01, uv.y);
        color = mix(color, cloud_rgb, cloud_mask * 0.92 * horizon_fade);
    }

    // 4. Distant misty mountains / shoreline ridges along the left horizon.
    let mtn_h = horizon - 0.024 - 0.028 * aero_fbm(vec2<f32>(uv.x * 7.5 + 1.2, 0.5)) * (1.0 - smoothstep(0.30, 0.58, uv.x));
    let mtn_m = smoothstep(mtn_h - 0.005, mtn_h + 0.006, uv.y) * (1.0 - smoothstep(horizon - 0.002, horizon + 0.006, uv.y));
    color = mix(color, vec3<f32>(0.54, 0.82, 0.96), mtn_m * 0.68);

    // 5. Futuristic glass skyline, arched bridge, mossy cliff, and smooth base waterfall.
    let city = aero_skyline_and_bridge(uv, horizon, horizon_col);
    color = mix(color, city.rgb, city.a);

    // 6. Base perspective-mapped turquoise water with reflections, sun path, splash, and shore lip.
    // Animated caustics, sparkles, and ripple highlights are composited live in `aero_water.wgsl`.
    let hill_top = aero_hill_y(uv.x);
    let water_mask = smoothstep(horizon - 0.003, horizon + 0.006, uv.y);
    if (water_mask > 0.001) {
        let wy = max(uv.y - horizon, 0.002);
        let water_g = clamp(wy / max(0.95 - horizon, 0.001), 0.0, 1.0);
        let wz = 1.0 / (wy + 0.042);

        let rip_x = (uv.x - 0.5) * wz * 1.45;
        let rip_n1 = sin(wz * 2.3 + sin(rip_x * 2.2) * 1.6);
        let rip_n2 = cos(wz * 4.1 + rip_x * 1.7);
        let distort_x = (rip_n1 * 0.005 + rip_n2 * 0.0025) * water_g;

        let refl_uv = vec2<f32>(uv.x + distort_x, max(horizon - wy * 0.82, 0.0));
        let r_sky_t = clamp(refl_uv.y / max(horizon, 0.001), 0.0, 1.0);
        var refl_col = mix(sky_mid, horizon_col, smoothstep(0.25, 1.0, r_sky_t));
        let r_city = aero_skyline_and_bridge(refl_uv, horizon, horizon_col);
        refl_col = mix(refl_col, r_city.rgb, r_city.a * 0.58);

        let w_near = vec3<f32>(0.22, 0.88, 0.98);
        let w_mid = vec3<f32>(0.04, 0.66, 0.92);
        let w_deep = vec3<f32>(0.02, 0.42, 0.78);
        var w_col = mix(w_near, w_mid, smoothstep(0.0, 0.46, water_g));
        w_col = mix(w_col, w_deep, smoothstep(0.40, 1.0, water_g));

        let fresnel_w = mix(0.58, 0.16, smoothstep(0.0, 0.75, water_g));
        w_col = mix(w_col, refl_col, fresnel_w);

        let sun_path_x = 0.14 + water_g * 0.05;
        let sun_path_w = 0.030 + water_g * 0.14;
        let sun_path = 1.0 - smoothstep(0.0, sun_path_w, abs(uv.x - sun_path_x));
        w_col = w_col + vec3<f32>(1.0, 0.99, 0.90) * sun_path * 0.16;

        let splash_d = length((uv - vec2<f32>(0.665, horizon + 0.022)) / vec2<f32>(0.056, 0.025));
        let splash = (1.0 - smoothstep(0.0, 1.0, splash_d)) * 0.86;
        w_col = mix(w_col, vec3<f32>(0.97, 0.995, 1.0), splash);

        let shore_dist = max(hill_top - uv.y, 0.0);
        let shore_foam = exp(-pow(shore_dist / 0.018, 2.0)) * step(uv.y, hill_top + 0.008);
        w_col = mix(w_col, vec3<f32>(0.78, 0.98, 1.0), shore_foam * 0.45);

        color = mix(color, clamp(w_col, vec3<f32>(0.0), vec3<f32>(1.0)), water_mask);
    }

    let horizon_haze = (1.0 - smoothstep(0.0, 0.032, abs(uv.y - horizon))) * 0.28;
    color = mix(color, horizon_col, horizon_haze);

    // 7. Diagonal lush grassy bank - cohesive painted-on meadow turf with soft organic edge.
    let edge_jitter = (aero_fbm(vec2<f32>(uv.x * 36.0, 1.7)) - 0.5) * 0.0085;
    let soft_hill_top = hill_top + edge_jitter;
    let hill_mask = smoothstep(soft_hill_top - 0.005, soft_hill_top + 0.006, uv.y);
    if (hill_mask > 0.001) {
        let turf_rgb = aero_grass_layer(uv, soft_hill_top, time);
        color = mix(color, turf_rgb, hill_mask);
    }

    // Subtle sunlit border boulder half-submerged in the lower-right shallow bay.
    let rock3_y = aero_hill_y(0.515);
    let rock3 = aero_single_boulder(uv, p, vec2<f32>(0.515 * aspect, rock3_y - 0.002), vec2<f32>(0.044, 0.024), 4.7, rock3_y + 0.006, 0.2);
    let r3_foam_d = length((p - vec2<f32>(0.515 * aspect, rock3_y + 0.004)) / vec2<f32>(0.056, 0.014));
    let r3_foam = (1.0 - smoothstep(0.65, 1.05, r3_foam_d)) * 0.42 * (1.0 - hill_mask);
    color = mix(color, vec3<f32>(0.90, 0.99, 1.0), r3_foam * (1.0 - rock3.a));
    if (rock3.a > 0.001) {
        color = mix(color, rock3.rgb, rock3.a);
    }

    // Two sunlit shoreline boulders sitting cleanly on top of the painted meadow.
    let rock1_y = aero_hill_y(0.275);
    let r1_c = vec2<f32>(0.275 * aspect, rock1_y + 0.012);
    let r1_sh_d = length((p - (r1_c + vec2<f32>(0.012, 0.022))) / vec2<f32>(0.064, 0.024));
    let r1_sh = (1.0 - smoothstep(0.35, 1.05, r1_sh_d)) * 0.46 * hill_mask;
    color = mix(color, vec3<f32>(0.03, 0.14, 0.02), r1_sh);

    let rock2_y = aero_hill_y(0.365);
    let r2_c = vec2<f32>(0.365 * aspect, rock2_y + 0.010);
    let r2_sh_d = length((p - (r2_c + vec2<f32>(0.008, 0.016))) / vec2<f32>(0.044, 0.017));
    let r2_sh = (1.0 - smoothstep(0.35, 1.05, r2_sh_d)) * 0.42 * hill_mask;
    color = mix(color, vec3<f32>(0.03, 0.14, 0.02), r2_sh);

    let rock1 = aero_single_boulder(uv, p, r1_c, vec2<f32>(0.060, 0.038), 1.3, rock1_y + 0.016, 0.45);
    let rock2 = aero_single_boulder(uv, p, r2_c, vec2<f32>(0.040, 0.025), 8.2, rock2_y + 0.012, 0.35);
    color = mix(color, rock1.rgb, rock1.a);
    color = mix(color, rock2.rgb, rock2.a);

    // Crisp daisies scattered organically across the diagonal bank and meadow.
    let f1 = aero_daisy(p, vec2<f32>(0.072 * aspect, aero_hill_y(0.072) + 0.095), 0.015, 0.18, 0.72);
    let f2 = aero_daisy(p, vec2<f32>(0.155 * aspect, aero_hill_y(0.155) + 0.094), 0.013, 0.72, 0.66);
    let f3 = aero_daisy(p, vec2<f32>(0.215 * aspect, aero_hill_y(0.215) + 0.078), 0.017, 0.42, 0.70);
    let f4 = aero_daisy(p, vec2<f32>(0.320 * aspect, aero_hill_y(0.320) + 0.056), 0.014, 0.95, 0.66);
    let f5 = aero_daisy(p, vec2<f32>(0.455 * aspect, aero_hill_y(0.455) + 0.028), 0.015, 0.26, 0.64);
    let f6 = aero_daisy(p, vec2<f32>(0.652 * aspect, aero_hill_y(0.652) + 0.022), 0.013, 0.60, 0.62);
    let f7 = aero_daisy(p, vec2<f32>(0.885 * aspect, aero_hill_y(0.885) + 0.018), 0.016, 0.35, 0.68);
    color = color * (1.0 - f1.a) + f1.rgb;
    color = color * (1.0 - f2.a) + f2.rgb;
    color = color * (1.0 - f3.a) + f3.rgb;
    color = color * (1.0 - f4.a) + f4.rgb;
    color = color * (1.0 - f5.a) + f5.rgb;
    color = color * (1.0 - f6.a) + f6.rgb;
    color = color * (1.0 - f7.a) + f7.rgb;

    // 8. Sculpted border tree trunk + mossy boulders nested around the base + lush canopy.
    let trunk = aero_tree_trunk(uv);
    color = mix(color, trunk.rgb, trunk.a * 0.94);

    let tb1_c = vec2<f32>(0.036 * aspect, 0.678);
    let tb1_sh = (1.0 - smoothstep(0.30, 1.05, length((p - (tb1_c + vec2<f32>(0.014, 0.022))) / vec2<f32>(0.068, 0.028)))) * 0.48 * hill_mask;
    color = mix(color, vec3<f32>(0.02, 0.12, 0.02), tb1_sh);

    let tb2_c = vec2<f32>(0.088 * aspect, 0.710);
    let tb2_sh = (1.0 - smoothstep(0.30, 1.05, length((p - (tb2_c + vec2<f32>(0.010, 0.016))) / vec2<f32>(0.048, 0.020)))) * 0.42 * hill_mask;
    color = mix(color, vec3<f32>(0.02, 0.12, 0.02), tb2_sh);

    let tb3_c = vec2<f32>(0.010 * aspect, 0.715);
    let tb3_sh = (1.0 - smoothstep(0.30, 1.05, length((p - (tb3_c + vec2<f32>(0.010, 0.016))) / vec2<f32>(0.046, 0.020)))) * 0.44 * hill_mask;
    color = mix(color, vec3<f32>(0.02, 0.12, 0.02), tb3_sh);

    let tb1 = aero_single_boulder(uv, p, tb1_c, vec2<f32>(0.056, 0.036), 3.1, 1.2, 0.95);
    let tb2 = aero_single_boulder(uv, p, tb2_c, vec2<f32>(0.038, 0.024), 6.4, 1.2, 0.78);
    let tb3 = aero_single_boulder(uv, p, tb3_c, vec2<f32>(0.040, 0.027), 9.7, 1.2, 1.0);
    color = mix(color, tb1.rgb, tb1.a);
    color = mix(color, tb2.rgb, tb2.a);
    color = mix(color, tb3.rgb, tb3.a);

    let leaves = aero_corner_leaves(p, time);
    color = color * (1.0 - leaves.a * 0.92) + leaves.rgb * 0.92;

    // Warm sunburst bloom filtering gently over the edge of the translucent upper-left leaves.
    let leaf_sun_d = length(p - vec2<f32>(0.155 * aspect, 0.035));
    let leaf_sun = exp(-pow(leaf_sun_d / 0.11, 2.0)) * 0.36;
    color = mix(color, vec3<f32>(1.0, 0.99, 0.88), leaf_sun);

    color = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
    return rune_from_srgb(vec4<f32>(color, 1.0));
}
