// Light in the air. `cover` is how much of what lies behind it the light hides: 0 is real light, which vanishes in front of white windows.
shader_type spatial;
render_mode unshaded, blend_premul_alpha, cull_disabled, depth_draw_never, shadows_disabled;
#include "look.gdshaderinc"

uniform sampler2D light_map : source_color, hint_default_white, filter_linear_mipmap;
uniform float brightness = 1.0;
// How far the brightest parts turn white.
uniform float whiteness = 0.6;
uniform float cover = 2.0;
// 1 lets a gap run around the middle of the picture, the sign for loading.
instance uniform float turning = 0.0;

void fragment() {
	vec4 picture = texture(light_map, UV);
	float high = max(picture.r, max(picture.g, picture.b));
	float low = min(picture.r, min(picture.g, picture.b));
	vec2 from_middle = UV - vec2(0.5);
	float tail = fract(atan(from_middle.y, from_middle.x) / TAU - 1.6 * TIME);
	high *= mix(1.0, 1.6 * smoothstep(0.15, 1.0, tail) * smoothstep(0.0, 0.04, 1.0 - tail), turning);
	vec3 light = mix(holo_color, vec3(1.0), low * whiteness) * high * picture.a * brightness * holo_strength;
	ALBEDO = light;
	ALPHA = 1.0 - exp(-cover * max(light.r, max(light.g, light.b)));
}
