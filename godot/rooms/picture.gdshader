shader_type spatial;
// A monitor that shows a picture, or nothing while its power is 0.

#include "glass.gdshaderinc"

uniform sampler2D picture : source_color, hint_default_black, filter_linear_mipmap_anisotropic, repeat_disable;

void fragment() {
	ALBEDO = GLASS;
	ROUGHNESS = GLASS_ROUGHNESS;
	EMISSION = shining(texture(picture, UV).rgb, UV, dot(NORMAL, VIEW));
}
