// The front glass of the camera, with the iris behind it.
shader_type spatial;

uniform sampler2D detail_map : source_color, filter_linear_mipmap_anisotropic;

void fragment() {
	ALBEDO = texture(detail_map, UV).rgb;
	ROUGHNESS = 0.1;
}
