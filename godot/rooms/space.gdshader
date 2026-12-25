shader_type sky;
// What the windows of a room look out on: stars in three sizes before a faint cloud of dust.

uniform vec3 dark : source_color = vec3(0.012, 0.016, 0.03);
uniform vec3 dust : source_color = vec3(0.16, 0.2, 0.36);
uniform vec3 warm_dust : source_color = vec3(0.35, 0.17, 0.1);
uniform float dust_strength : hint_range(0.0, 1.0) = 0.6;
uniform float star_strength = 2.2;

vec3 random3(vec3 cell) {
	cell = fract(cell * vec3(0.1031, 0.1030, 0.0973));
	cell += dot(cell, cell.yxz + 33.33);
	return fract((cell.xxy + cell.yxx) * cell.zyx);
}

float noise(vec3 at) {
	vec3 cell = floor(at);
	vec3 part = smoothstep(0.0, 1.0, fract(at));
	float sum = 0.0;
	for (int corner = 0; corner < 8; corner++) {
		vec3 offset = vec3(float(corner & 1), float((corner >> 1) & 1), float((corner >> 2) & 1));
		vec3 weight = mix(1.0 - part, part, offset);
		sum += random3(cell + offset).x * weight.x * weight.y * weight.z;
	}
	return sum;
}

float cloud(vec3 at) {
	return noise(at) * 0.5 + noise(at * 2.1 + 7.0) * 0.27 + noise(at * 4.3 + 3.0) * 0.15 + noise(at * 8.9) * 0.08;
}

// Space is divided into cells, and some of them hold a star.
vec3 stars(vec3 direction, float cells, float share, float size) {
	vec3 at = direction * cells;
	vec3 cell = floor(at);
	vec3 random = random3(cell);
	if (random.x > share) {
		return vec3(0.0);
	}
	vec3 middle = normalize(cell + 0.3 + 0.4 * random3(cell + 17.0)) * cells;
	float shine = smoothstep(size, 0.0, distance(at, middle));
	vec3 tint = mix(vec3(1.0, 0.82, 0.65), vec3(0.7, 0.83, 1.0), random.y);
	return tint * shine * shine * (0.25 + 0.75 * random.z * random.z);
}

void sky() {
	float band = 1.0 - abs(dot(EYEDIR, normalize(vec3(0.5, 0.75, -0.35))));
	float thickness = cloud(EYEDIR * 2.6 + 4.0);
	float amount = smoothstep(0.35, 0.8, thickness) * smoothstep(0.25, 1.0, band);
	vec3 glow = mix(dust, warm_dust, smoothstep(0.4, 0.7, cloud(EYEDIR * 1.7 + 11.0)));
	COLOR = dark + glow * amount * dust_strength;
	COLOR += star_strength * (stars(EYEDIR, 24.0, 0.08, 0.075) * 2.0 + stars(EYEDIR, 60.0, 0.09, 0.12) + stars(EYEDIR, 130.0, 0.1, 0.17) * 0.5);
}
