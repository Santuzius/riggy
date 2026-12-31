// The slots and focus scale take the hologram colour. The fixed focus index uses the marking paint.
shader_type spatial;
render_mode unshaded;
#include "look.gdshaderinc"

uniform bool use_marking_color = false;
uniform bool follows_body_light = false;
uniform float brightness = 0.7;

void fragment() {
	vec3 tint = use_marking_color ? marking_color : holo_color;
	ALBEDO = brightness * tint * (follows_body_light ? body_light_strength : 1.0);
}
