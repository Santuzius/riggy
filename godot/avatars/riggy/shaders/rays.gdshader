// The light between the projector and a picture, one triangle per stroke. UV.y is the way from the projector to the picture, UV.x / UV.y the place along the stroke, UV2.x its light, COLOR when it begins and ends to appear.
shader_type spatial;
render_mode unshaded, blend_premul_alpha, cull_disabled, depth_draw_never, shadows_disabled;
#include "look.gdshaderinc"

// How much of the picture is drawn.
instance uniform float drawn = 1.0;
uniform float brightness = 1.1;
// The ray that follows the pen.
uniform float pen_brightness = 1.3;
uniform float cover = 1.0;

void fragment() {
	float way = UV.y;
	float along = UV.x / max(way, 0.0001);
	float progress = clamp((drawn - COLOR.r) / max(COLOR.g - COLOR.r, 0.004), 0.0, 1.0);
	float reached = step(0.001, progress) * (1.0 - smoothstep(progress, progress + 0.02, along) * step(progress, 0.999));
	// Light that spreads becomes weaker.
	float strength = 0.25 / (way + 0.15);
	float edges = smoothstep(0.0, 0.08, along) * smoothstep(0.0, 0.08, 1.0 - along);
	float shimmer = 0.85 + 0.15 * sin(7.0 * TIME + 40.0 * COLOR.r);
	float pen = step(0.001, progress) * step(progress, 0.999) * exp(-pow((along - progress) / 0.12, 2.0));
	vec3 light = holo_color * holo_strength * strength * (brightness * UV2.x * reached * edges * shimmer + pen_brightness * pen);
	ALBEDO = light;
	ALPHA = 1.0 - exp(-cover * max(light.r, max(light.g, light.b)));
}
