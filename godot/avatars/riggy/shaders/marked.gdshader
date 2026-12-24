// Bare or painted metal with markings where the mask is red.
shader_type spatial;
#include "look.gdshaderinc"

uniform sampler2D detail_map : source_color, filter_linear_mipmap_anisotropic;
uniform sampler2D mask_map : hint_default_black, filter_linear_mipmap_anisotropic;
uniform sampler2D orm_map : filter_linear_mipmap_anisotropic;
uniform sampler2D normal_map : hint_normal, filter_linear_mipmap_anisotropic;

void fragment() {
	vec3 orm = texture(orm_map, UV).rgb;
	ALBEDO = mix(texture(detail_map, UV).rgb, marking_color, texture(mask_map, UV).r);
	ROUGHNESS = orm.g;
	METALLIC = orm.b;
	NORMAL_MAP = texture(normal_map, UV).rgb;
}
