// Where the pictures are: on the glass dome in front of the camera, in the space of Riggy's body. They are drawn on it so that they look flat and straight for the user in front of Riggy; from the side they bend with the glass.

// The eye of the user while Riggy looks straight ahead.
instance uniform vec3 eye = vec3(0.0, 0.0, 6.0);
// How large the picture is; 1 is its usual size.
instance uniform float size = 1.0;

// The flat picture that the user seems to see: its size, and how far it is in front of the middle of the body. `lids.rs` knows the same numbers.
const float SCALE = 0.36;
const float FLAT = 0.56;
// The ball that the dome of `riggy.glb` is a part of. The picture is a little in front of the glass.
const float BALL = -0.0903;
const float RADIUS = 0.6663;

// Where the line from the eye to a point of the flat picture meets the glass.
vec3 on_glass(vec2 point) {
	vec3 along = normalize(vec3(point * size * SCALE, FLAT) - eye);
	vec3 to_middle = vec3(0.0, 0.0, BALL) - eye;
	float half_way = dot(along, to_middle);
	return eye + along * (half_way - sqrt(max(half_way * half_way - dot(to_middle, to_middle) + RADIUS * RADIUS, 0.0)));
}
