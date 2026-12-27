// The light between the projectors and a picture, a triangle per piece of a stroke. The projectors sit in a ring that turns, and hand the pieces over to each other. VERTEX is the projector while the ring is in the middle, or a place in the flat picture. UV.y is the way from the projector to the picture, UV.x / UV.y the place across the triangle, UV2.y / UV.y that along the stroke, UV2.x its light, COLOR when the stroke begins and ends to appear, and from which focus to which this projector draws the piece.
shader_type spatial;
render_mode unshaded, blend_premul_alpha, cull_disabled, depth_draw_never, shadows_disabled;
#include "holo.gdshaderinc"
#include "dome.gdshaderinc"

// How much of the picture is drawn.
instance uniform float drawn = 1.0;
// 1 lets a gap run round the picture, as in `picture.gdshader`.
instance uniform float turning = 0.0;
// How far the camera looks, from 0 to 1. The ring turns with it.
instance uniform float focus = 0.5;
uniform float brightness = 2.4;
// The ray that follows the pen.
uniform float pen_brightness = 1.8;
uniform float cover = 1.0;
// How far the ring turns; `camera.rs` knows the same number.
const float TURN = 0.5 * PI;
// How much the focus changes while a piece is handed over.
const float SOFT = 0.012;

void vertex() {
	if (UV.y > 0.5) {
		VERTEX = on_glass(VERTEX.xy);
	} else {
		float turned = TURN * (focus - 0.5);
		VERTEX.xy = mat2(vec2(cos(turned), sin(turned)), vec2(-sin(turned), cos(turned))) * VERTEX.xy;
	}
}

void fragment() {
	// At the edge of a triangle the values can lie a little beyond those of its corners.
	float way = clamp(UV.y, 0.0, 1.0);
	float across = UV.x / max(way, 0.0001);
	float along = UV2.y / max(way, 0.0001);
	float progress = clamp((drawn - COLOR.r) / max(COLOR.g - COLOR.r, 0.004), 0.0, 1.0);
	float reached = step(0.001, progress) * (1.0 - smoothstep(progress, progress + 0.02, along) * step(progress, 0.999));
	// A piece that is drawn from the first or to the last focus is not handed over there.
	float mine = max(smoothstep(-SOFT, SOFT, focus - COLOR.b), step(COLOR.b, 0.0)) * max(smoothstep(-SOFT, SOFT, COLOR.a - focus), step(1.0, COLOR.a));
	// Light that spreads becomes weaker; the picture and the camera behind it stay clear.
	float strength = pow(1.0 - way, 2.2) + 0.1;
	float edges = smoothstep(0.0, 0.3, across) * smoothstep(0.0, 0.3, 1.0 - across);
	float shimmer = 0.85 + 0.15 * sin(7.0 * TIME + 40.0 * COLOR.r);
	float to_pen = (along - progress) / 0.12;
	float pen = step(0.001, progress) * step(progress, 0.999) * exp(-to_pen * to_pen);
	float tail = fract(mix(COLOR.r, COLOR.g, along) - 1.6 * TIME);
	strength *= mine * mix(1.0, 1.3 * smoothstep(0.15, 1.0, tail) * smoothstep(0.0, 0.04, 1.0 - tail), turning);
	vec3 light = holo_color * holo_strength * strength * (brightness * UV2.x * reached * edges * shimmer + pen_brightness * pen);
	ALBEDO = light;
	ALPHA = 1.0 - exp(-cover * max(light.r, max(light.g, light.b)));
}
