// The front glass of the camera, with the iris behind it. The picture shows the iris half open for Blender (`scripts/draw_camera.py`); here its blades move, so they are drawn anew in the same way.
shader_type spatial;

uniform sampler2D detail_map : source_color, filter_linear_mipmap_anisotropic;
// How wide the iris is open, as a part of the lens. The other materials of the same mesh have values of their own (`look.gdshaderinc`), so this one takes the last place.
instance uniform float opening : instance_index(15) = 0.34;

const int BLADES = 9;
const float STEP = TAU / float(BLADES);
// How large the lens is in the picture, and which part of it the blades fill.
const float LENS = 0.49;
const float INSIDE = 0.80;
// The opening in the picture, and how far the blades turn while they open, in radians for the whole lens.
const float DRAWN = 0.34;
const float TURN = 1.6;

// 1 where `way` is above 0, with an edge as soft as a pixel.
float over(float way, float pixel) {
	return clamp(way / pixel + 0.5, 0.0, 1.0);
}

float glow(vec2 point, vec2 middle, vec2 size) {
	vec2 way = (point - middle) / size;
	return 0.6 * exp(-dot(way, way));
}

// Colours as on the screen, like those of the picture.
vec3 iris(vec2 point, float pixel) {
	vec3 color = vec3(0.28, 0.295, 0.32);
	float corner = opening * tan(STEP / 2.0);
	float hole = 1.0;
	for (int blade = 0; blade < BLADES; blade++) {
		float angle = float(blade) * STEP + TURN * (opening - DRAWN);
		vec2 out_there = vec2(cos(angle), sin(angle));
		float away = dot(point, out_there) - opening;
		float along = over(dot(point, vec2(-out_there.y, out_there.x)) + corner, pixel);
		// Each blade goes on along one side of the opening, and throws a shadow on the next one.
		color *= 1.0 - 0.45 * clamp(1.0 - away / 0.16, 0.0, 1.0) * over(away, pixel) * along;
		float line = clamp((0.006 - abs(away)) / pixel + 0.5, 0.0, 1.0) * min(0.012 / pixel, 1.0);
		color = mix(color, vec3(0.56, 0.58, 0.62), 0.8 * line * along);
		hole *= over(-0.005 - away, pixel);
	}
	color = mix(color, vec3(0.006, 0.006, 0.008), hole);
	// The coating shimmers in two weak colours.
	color = mix(color, vec3(0.24, 0.18, 0.42), glow(point, vec2(-0.30, 0.34), vec2(0.34, 0.20)));
	return mix(color, vec3(0.09, 0.28, 0.28), glow(point, vec2(0.32, -0.38), vec2(0.30, 0.16)));
}

void fragment() {
	vec2 point = vec2(UV.x - 0.5, 0.5 - UV.y) / LENS;
	float pixel = max(length(fwidth(point)) * 0.7, 1e-4);
	vec3 inside = pow(iris(point, pixel), vec3(2.2));
	ALBEDO = mix(texture(detail_map, UV).rgb, inside, over(INSIDE - length(point), pixel));
	ROUGHNESS = 0.1;
}
