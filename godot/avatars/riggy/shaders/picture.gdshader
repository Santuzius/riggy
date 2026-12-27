// A picture of glowing strokes on the glass dome, a row of rectangles per stroke. VERTEX is the place in the flat picture, UV the place along and across the stroke, UV2 its length and width, COLOR when it begins and ends to appear, its light, and whether pulses run along it.
shader_type spatial;
render_mode unshaded, blend_premul_alpha, cull_disabled, depth_draw_never, shadows_disabled;
#include "holo.gdshaderinc"
#include "dome.gdshaderinc"

// How much of the picture is drawn.
instance uniform float drawn = 1.0;
// 1 lets a gap run round the picture in the order in which it is drawn, the sign for loading.
instance uniform float turning = 0.0;
uniform float brightness = 1.0;
// The camera can be seen through the light. It is dark, so the light is clear enough.
uniform float cover = 1.0;
// How soft the edge of a stroke is, as a part of its width.
uniform float softness = 0.25;
// How far the light reaches beyond a stroke; `projection.rs` knows the same number.
const float GLOW = 0.09;

void vertex() {
	VERTEX = on_glass(VERTEX.xy);
}

void fragment() {
	float progress = clamp((drawn - COLOR.r) / max(COLOR.g - COLOR.r, 0.004), 0.0, 1.0);
	float end = UV2.x * progress;
	float distance_to_stroke = length(vec2(UV.x - clamp(UV.x, 0.0, end), UV.y)) - 0.5 * UV2.y;
	float soft = max(length(vec2(dFdx(UV.y), dFdy(UV.y))), 0.001);
	soft = max(soft, softness * UV2.y);
	float core = 1.0 - smoothstep(-soft, soft, distance_to_stroke);
	float glow = 1.0 - clamp(distance_to_stroke / GLOW, 0.0, 1.0);
	// The pen is brighter than what it has drawn.
	float to_pen = (UV.x - end) / 0.06;
	float pen = step(progress, 0.999) * exp(-to_pen * to_pen);
	float pulse = COLOR.a * step(0.999, progress) * pow(fract(0.6 * UV.x - 0.8 * TIME + 7.0 * COLOR.b), 6.0);
	float amount = (core + 0.3 * glow * glow) * (COLOR.b + pen + 1.5 * pulse) * step(0.001, progress);
	float tail = fract(mix(COLOR.r, COLOR.g, clamp(UV.x / max(UV2.x, 0.0001), 0.0, 1.0)) - 1.6 * TIME);
	amount *= mix(1.0, 1.3 * smoothstep(0.15, 1.0, tail) * smoothstep(0.0, 0.04, 1.0 - tail), turning);
	vec3 light = holo_color * amount * brightness * holo_strength;
	ALBEDO = light;
	ALPHA = 1.0 - exp(-cover * max(light.r, max(light.g, light.b)));
}
