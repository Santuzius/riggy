// The light between the projector and a picture, one triangle per stroke. UV.y is the way from the projector to the picture, UV.x / UV.y the place along the stroke, UV2.x its light, COLOR when it begins and ends to appear.
shader_type spatial;
render_mode unshaded, blend_premul_alpha, cull_disabled, depth_draw_never, shadows_disabled;
#include "look.gdshaderinc"

// How much of the picture is drawn.
instance uniform float drawn = 1.0;
// 1 lets a gap run round the picture, as in `picture.gdshader`.
instance uniform float turning = 0.0;
uniform float brightness = 1.6;
// The ray that follows the pen.
uniform float pen_brightness = 1.8;
uniform float cover = 1.0;
// How far the light is seen from the projector, in the units of the picture. The picture and the lenses behind it stay clear.
uniform float reach = 0.42;

varying vec3 place;

void vertex() {
	place = VERTEX;
}

void fragment() {
	float way = UV.y;
	float along = UV.x / max(way, 0.0001);
	float progress = clamp((drawn - COLOR.r) / max(COLOR.g - COLOR.r, 0.004), 0.0, 1.0);
	float reached = step(0.001, progress) * (1.0 - smoothstep(progress, progress + 0.02, along) * step(progress, 0.999));
	// Light that spreads becomes weaker. The exponent lets it look even on the screen.
	float strength = 0.25 / (way + 0.15) * pow(max(1.0 - length(place) / reach, 0.0), 2.2);
	float edges = smoothstep(0.0, 0.08, along) * smoothstep(0.0, 0.08, 1.0 - along);
	float shimmer = 0.85 + 0.15 * sin(7.0 * TIME + 40.0 * COLOR.r);
	float pen = step(0.001, progress) * step(progress, 0.999) * exp(-pow((along - progress) / 0.12, 2.0));
	float tail = fract(mix(COLOR.r, COLOR.g, along) - 1.6 * TIME);
	strength *= mix(1.0, 1.3 * smoothstep(0.15, 1.0, tail) * smoothstep(0.0, 0.04, 1.0 - tail), turning);
	vec3 light = holo_color * holo_strength * strength * (brightness * UV2.x * reached * edges * shimmer + pen_brightness * pen);
	ALBEDO = light;
	ALPHA = 1.0 - exp(-cover * max(light.r, max(light.g, light.b)));
}
