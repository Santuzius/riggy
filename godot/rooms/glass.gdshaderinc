// The glass of a monitor. Switched off it is black and shows only what the room reflects in it.

// From off to on: first the light behind the picture, then the picture itself.
uniform float power : hint_range(0.0, 1.0) = 0.0;
uniform float brightness = 1.25;

const vec3 GLASS = vec3(0.008);
const float GLASS_ROUGHNESS = 0.14;

vec3 shining(vec3 picture, vec2 place, float facing) {
	float backlight = smoothstep(0.0, 0.3, power);
	float shown = smoothstep(0.3, 1.0, power);
	// Black is not quite dark, least of all at the edges, where the lamps are.
	vec2 to_edge = min(place, 1.0 - place);
	float leak = 0.006 + 0.012 * exp(-28.0 * min(to_edge.x, to_edge.y));
	vec3 seen = vec3(0.75, 0.9, 1.0) * leak * backlight + picture * brightness * shown;
	// Seen from the side it is darker.
	return seen * mix(0.45, 1.0, smoothstep(0.05, 0.75, facing));
}
