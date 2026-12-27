// What shines on the camera: the light behind the slots in the colour of the hologram, or the scales in that of the markings.
shader_type spatial;
render_mode unshaded;
#include "look.gdshaderinc"

uniform bool is_marking = false;
uniform float brightness = 0.7;

void fragment() {
	ALBEDO = brightness * (is_marking ? marking_color : holo_color * body_light_strength);
}
