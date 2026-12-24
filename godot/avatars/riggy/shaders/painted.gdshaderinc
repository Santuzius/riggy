// A painted part. The detail map holds what keeps its colour. The mask says where paint goes and how bright: red MAIN_PAINT, green ACCENT_PAINT (1 = twice the colour), blue the lights, alpha the stickers. Define both paints before including this.
#include "look.gdshaderinc"

uniform sampler2D detail_map : source_color, filter_linear_mipmap_anisotropic;
uniform sampler2D mask_map : filter_linear_mipmap_anisotropic;
uniform sampler2D orm_map : filter_linear_mipmap_anisotropic;
uniform sampler2D normal_map : hint_normal, filter_linear_mipmap_anisotropic;

void fragment() {
	vec4 mask = texture(mask_map, UV);
	vec3 paint = texture(detail_map, UV).rgb + 2.0 * (mask.r * MAIN_PAINT + mask.g * ACCENT_PAINT);
#ifdef STICKERS_PLAIN
	paint += max(2.0 * mask.a - 1.0, 0.0);
	paint = mix(paint, MAIN_PAINT, step(0.25, mask.a) * STICKERS_PLAIN);
#endif
	vec3 orm = texture(orm_map, UV).rgb;
	ALBEDO = paint;
	ROUGHNESS = orm.g;
	METALLIC = orm.b;
	NORMAL_MAP = texture(normal_map, UV).rgb;
	EMISSION = holo_color * mask.b * body_light_strength;
}
