// A lens whose vivid parts take the colour of the hologram and shine; its grey parts stay grey.
shader_type spatial;
#include "look.gdshaderinc"

uniform sampler2D detail_map : source_color, filter_linear_mipmap;
uniform float glow = 0.8;

void fragment() {
	vec3 picture = texture(detail_map, UV).rgb;
	float high = max(picture.r, max(picture.g, picture.b));
	float low = min(picture.r, min(picture.g, picture.b));
	float saturation = (high - low) / (high + 0.001);
	float vivid = (high - low) * clamp((saturation - 0.25) / 0.35, 0.0, 1.0);
	ALBEDO = vec3(low) + 0.8 * vivid * holo_color;
	ROUGHNESS = 0.12;
	EMISSION = holo_color * vivid * glow * holo_strength;
}
