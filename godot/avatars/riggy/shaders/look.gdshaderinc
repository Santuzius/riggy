// What can be chosen for each Riggy, set on its meshes with `set_instance_shader_parameter`. The names are those of the scene properties in Blender, the defaults are Riggy's own. All colours are linear.
instance uniform vec3 holo_color = vec3(0.92158, 0.17465, 0.0);
instance uniform vec3 paint_primary = vec3(0.01521, 0.01521, 0.01521);
instance uniform vec3 paint_secondary = vec3(0.18116, 0.03689, 0.00651);
instance uniform vec3 lid_color = vec3(0.01521, 0.01521, 0.01521);
instance uniform vec3 nozzle_color = vec3(0.00368, 0.00368, 0.00368);
instance uniform vec3 marking_color = vec3(0.95597, 0.30947, 0.00243);
instance uniform vec3 stripe_color = vec3(0.95597, 0.30947, 0.00243);
instance uniform vec3 stripe_dark_color = vec3(0.00368, 0.00368, 0.00368);
instance uniform float holo_strength = 1.0;
instance uniform float body_light_strength = 1.0;
// 1 paints the arrows, stripes or nozzles in one colour, without markings.
instance uniform float arrows_plain = 0.0;
instance uniform float stripes_plain = 0.0;
instance uniform float nozzles_plain = 0.0;
