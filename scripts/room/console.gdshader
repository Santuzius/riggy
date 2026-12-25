shader_type spatial;
// A console of the kit whose small lamps live: the alpha channel of `glow` holds a random number for every lamp.

uniform sampler2D color : source_color, filter_linear_mipmap_anisotropic;
uniform sampler2D relief : hint_normal, filter_linear_mipmap_anisotropic;
uniform sampler2D surface : hint_default_white, filter_linear_mipmap;
uniform sampler2D glow : source_color, filter_linear_mipmap;
uniform float tint = 1.0;
uniform float strength = 3.0;
// The share of lamps that go on and off, and how often in a second a lamp may change.
uniform float restless : hint_range(0.0, 1.0) = 0.35;
uniform float pace = 0.9;

float random(float seed) {
	return fract(sin(seed * 91.345) * 47453.5453);
}

void fragment() {
	vec3 shares = texture(surface, UV).rgb;
	ALBEDO = texture(color, UV).rgb * tint;
	NORMAL_MAP = texture(relief, UV).rgb;
	AO = shares.r;
	ROUGHNESS = shares.g;
	METALLIC = shares.b;
	vec4 light = texture(glow, UV);
	// Rounded, because the compressed texture is not exact.
	float lamp = round(light.a * 63.0);
	float on = 1.0;
	if (random(lamp) < restless) {
		float beat = TIME * pace * (0.5 + random(lamp + 5.0)) + random(lamp + 9.0) * 10.0;
		on = random(lamp + floor(beat) * 0.37) < 0.6 ? 1.0 : 0.08;
	}
	EMISSION = light.rgb * strength * on;
}
