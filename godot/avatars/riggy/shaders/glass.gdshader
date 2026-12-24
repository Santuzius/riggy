// Only the reflections of the glass can be seen, stronger towards its edge.
shader_type spatial;
render_mode cull_back, depth_draw_never;

void fragment() {
	float edge = pow(1.0 - clamp(dot(NORMAL, VIEW), 0.0, 1.0), 5.0);
	ALBEDO = vec3(0.0);
	ROUGHNESS = 0.05;
	SPECULAR = 0.35;
	ALPHA = 0.02 + 0.6 * edge;
}
