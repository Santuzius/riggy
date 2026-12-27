shader_type spatial;
// What the large monitor shows as long as no agent has anything for it: Riggy's ring, which breathes and sends out waves, on faint lines.

#include "glass.gdshaderinc"

uniform vec3 ground : source_color = vec3(0.05, 0.2, 0.3);
uniform vec3 lines : source_color = vec3(0.15, 0.5, 0.7);
uniform vec3 light : source_color = vec3(0.965, 0.455, 0.0);
// How bright the ground is in the corners, and how much of it the ring covers: on a dark one it only adds its light.
uniform float corners = 0.4;
uniform float cover = 0.0;
// Width divided by height.
uniform float format = 1.7778;
uniform float strength = 1.3;

float band(float distance_to_middle, float width) {
	float soft = fwidth(distance_to_middle);
	return smoothstep(width + soft, width - soft, abs(distance_to_middle));
}

void fragment() {
	vec2 at = (UV - 0.5) * vec2(format, 1.0);
	float away = length(at);
	vec2 grid = abs(fract(at * 10.0 + 0.5) - 0.5) / 10.0;
	float mesh = band(min(grid.x, grid.y), 0.0012) * smoothstep(0.9, 0.1, away);
	float breath = 0.5 + 0.5 * sin(TIME * 1.1);
	float ring = band(away - 0.17 - 0.006 * breath, 0.014);
	float halo = exp(-abs(away - 0.17) * 16.0) * (0.12 + 0.1 * breath);
	float wave_place = fract(TIME * 0.12) * 0.8 + 0.18;
	float wave = band(away - wave_place, 0.003) * smoothstep(0.98, 0.18, wave_place);
	float edge = smoothstep(0.75, 0.35, length((UV - 0.5) * vec2(1.0, 1.0)));
	float shape = ring * strength + halo + wave * 0.5;
	vec3 picture = mix(ground + lines * mesh, mix(ground, lines, mesh), cover) * mix(corners, 1.0, edge) * (1.0 - cover * min(shape, 1.0)) + light * shape;
	ALBEDO = GLASS;
	ROUGHNESS = GLASS_ROUGHNESS;
	EMISSION = shining(picture, UV, dot(NORMAL, VIEW));
}
