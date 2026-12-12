// Night lighting over the map: a post-process on the map camera's picture.
// See lighting.rs: the lights come from the game (gunfire, explosions,
// fires, the bases' lights, Tiberium), in map pixels.
//
// Only multiplies what is there: black (the shroud) stays black, so no
// light shows what the player hasn't seen.

struct Light {
    // x, y in map pixels (world units), radius, unused.
    at: vec4<f32>,
    // rgb, strength.
    color: vec4<f32>,
}

// A thermal sight's beam: see thermal.rs.
struct Beam {
    // Where it starts (world units), and which way it points.
    at: vec4<f32>,
    // Its reach, how much wider it gets with distance, and 1 if it's a round
    // patch (a drone looking down) rather than a beam.
    shape: vec4<f32>,
}

struct Night {
    // The camera's centre (world units), world units per logical pixel, and
    // physical pixels per logical pixel.
    view: vec4<f32>,
    // The map's viewport in the window (beside the sidebar, under the
    // tabs): its centre and size in logical pixels. The pass covers the
    // whole window.
    port: vec4<f32>,
    // mode (1 night, 2 night vision), banded (0 or 1), seconds, light count.
    params: vec4<f32>,
    // The light everywhere (rgb), and how much colour is left in it (a).
    ambient: vec4<f32>,
    lights: array<Light, 128>,
    // How many beams, unused.
    thermal: vec4<f32>,
    beams: array<Beam, 16>,
}

struct FullscreenVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;
@group(0) @binding(2) var<uniform> night: Night;

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// How much of a beam there is at a point: as `Beam::strength`.
fn beam_at(b: Beam, p: vec2<f32>) -> f32 {
    let to = p - b.at.xy;
    let far = 1.0 - smoothstep(0.9, 1.0, length(to) / b.shape.x);
    if b.shape.z > 0.5 {
        return far;
    }
    let along = dot(to, b.at.zw);
    let across = abs(to.x * b.at.w - to.y * b.at.z);
    let edge = along * b.shape.y + 8.0;
    return (1.0 - smoothstep(edge - 6.0, edge + 4.0, across))
        * smoothstep(8.0, 30.0, along)
        * far;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let scene = textureSample(screen_texture, texture_sampler, in.uv);
    let banded = night.params.y > 0.5;

    // Where on the map this pixel is: in the banded look, the middle of
    // its map pixel, so the light falls in whole map pixels.
    let logical = in.position.xy / night.view.w;
    var world = night.view.xy + (logical - night.port.xy) * night.view.z * vec2<f32>(1.0, -1.0);
    if banded {
        world = floor(world) + vec2<f32>(0.5);
    }

    var light = vec3<f32>(0.0);
    let count = i32(night.params.w);
    for (var i = 0; i < count; i++) {
        let l = night.lights[i];
        let d = distance(world, l.at.xy) / l.at.z;
        if d < 1.0 {
            let f = 1.0 - d * d;
            light += l.color.rgb * (l.color.a * f * f);
        }
    }
    if banded {
        light = floor(light * 5.0 + 0.5) / 5.0;
    }

    if night.params.x > 1.5 {
        // Night vision: the picture's brightness, amplified, in phosphor
        // green; strong lights flare towards white. Grain, and a darker rim.
        let gain = 2.4 + 2.0 * luminance(light);
        var v = clamp(luminance(scene.rgb) * gain, 0.0, 1.0);
        // (The grain changes ten times a second, not every frame.)
        let step = floor(night.params.z * 10.0);
        let grain = hash(floor(in.position.xy * 0.5) + vec2<f32>(fract(step * 0.618) * 97.0)) - 0.5;
        v = clamp(v + grain * 0.07 * (0.2 + v), 0.0, 1.0);
        let rim = (logical - night.port.xy) / night.port.zw;
        let vignette = clamp(1.0 - 1.1 * dot(rim, rim), 0.0, 1.0);
        let flare = max(v - 0.8, 0.0) * 2.5;
        let green = vec3<f32>(0.10, 1.0, 0.22) * v + vec3<f32>(0.5, 0.3, 0.5) * flare;
        return vec4<f32>(green * vignette, scene.a);
    }

    // Night: the moonlight everywhere, and the lights. Little colour in the
    // dark; full colour where lit.
    let lit = night.ambient.rgb + light;
    let colour = clamp(max(max(light.r, light.g), light.b) + night.ambient.a, 0.0, 1.0);
    let grey = vec3<f32>(luminance(scene.rgb));
    var rgb = mix(grey, scene.rgb, colour) * lit;

    // In a thermal sight: the ground a dim grey-green, the warm (drawn far
    // brighter than the ground ever is) white. Light to see by overrules it.
    var beam = 0.0;
    for (var i = 0; i < i32(night.thermal.x); i++) {
        beam = max(beam, beam_at(night.beams[i], world));
    }
    beam *= 1.0 - smoothstep(0.1, 0.5, max(max(light.r, light.g), light.b));
    if beam > 0.0 {
        let l = luminance(scene.rgb);
        let ground = vec3<f32>(0.62, 1.0, 0.74) * (0.5 * l / (1.0 + l));
        let sight = mix(ground, vec3<f32>(0.95, 1.0, 0.96), smoothstep(0.45, 0.95, l));
        rgb = mix(rgb, sight, beam);
    }
    return vec4<f32>(rgb, scene.a);
}
