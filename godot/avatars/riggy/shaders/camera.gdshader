// The metal of the camera, coated or bare. The lines that the lathe left on it run around its axis.
shader_type spatial;

uniform sampler2D lines_map : hint_normal, filter_linear_mipmap_anisotropic, repeat_enable;
// How bright it is, from 0 to 1.
uniform float tint = 0.045;
uniform float roughness = 0.34;
uniform float metallic = 0.75;
// How much light it reflects if it is no metal, from 0 to 1.
uniform float specular = 0.5;
// How deep the lines are.
uniform float lines = 1.0;

void fragment() {
	ALBEDO = tint * vec3(1.0, 1.0, 1.04);
	ROUGHNESS = roughness;
	METALLIC = metallic;
	SPECULAR = specular;
	NORMAL_MAP = texture(lines_map, UV).rgb;
	NORMAL_MAP_DEPTH = lines;
}
