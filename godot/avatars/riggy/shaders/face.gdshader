// The dark parts of the face and the main lens: one picture, darkened.
shader_type spatial;

uniform sampler2D detail_map : source_color, filter_linear_mipmap_anisotropic;
uniform float brightness = 1.0;
uniform float roughness = 0.4;
uniform float metallic = 0.6;

void fragment() {
	ALBEDO = texture(detail_map, UV).rgb * brightness;
	ROUGHNESS = roughness;
	METALLIC = metallic;
}
