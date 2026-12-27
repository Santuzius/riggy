shader_type spatial;
// The monitor for the settings: a gear wheel that turns slowly.

#include "glass.gdshaderinc"

uniform vec3 ground : source_color = vec3(0.05, 0.2, 0.3);
uniform vec3 light : source_color = vec3(0.45, 0.85, 1.0);
// How bright the ground is in the corners, and how much of it the wheel covers: on a dark one it only adds its light.
uniform float corners = 0.4;
uniform float cover = 0.0;
// Width divided by height.
uniform float format = 1.0;
uniform float teeth = 8.0;
// Radii of the hole, the wheel without its teeth and the wheel with them, as parts of the shorter side.
uniform float hole = 0.12;
uniform float body = 0.235;
uniform float tip = 0.315;

void fragment() {
	vec2 at = (UV - 0.5) * vec2(format, 1.0) / min(format, 1.0);
	float away = length(at);
	// From -0.5 to 0.5 across one tooth and half the gap on each side of it.
	float turn = fract(atan(at.y, at.x) / TAU * teeth + TIME * 0.12) - 0.5;
	// Teeth get narrower towards their tips.
	float along = clamp((away - body) / (tip - body), 0.0, 1.0);
	float beside = (abs(turn) - mix(0.3, 0.2, along)) * TAU / teeth * away;
	float tooth = max(beside, away - tip);
	float wheel = max(min(away - body, tooth), hole - away);
	float soft = fwidth(away) + 0.001;
	float shape = smoothstep(soft, -soft, wheel);
	float halo = exp(-max(wheel, 0.0) * 22.0) * 0.12;
	float edge = smoothstep(0.75, 0.35, length(UV - 0.5));
	vec3 picture = ground * mix(corners, 1.0, edge) * (1.0 - cover * min(shape + halo, 1.0)) + light * (shape + halo);
	ALBEDO = GLASS;
	ROUGHNESS = GLASS_ROUGHNESS;
	EMISSION = shining(picture, UV, dot(NORMAL, VIEW));
}
