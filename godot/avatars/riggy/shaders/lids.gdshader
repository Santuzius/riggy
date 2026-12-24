shader_type spatial;
#define MAIN_PAINT lid_color
#define ACCENT_PAINT mix(marking_color, lid_color, arrows_plain)
#include "painted.gdshaderinc"
