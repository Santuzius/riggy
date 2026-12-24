shader_type spatial;
#define MAIN_PAINT nozzle_color
#define ACCENT_PAINT mix(marking_color, nozzle_color, nozzles_plain)
#define STICKERS_PLAIN nozzles_plain
#include "painted.gdshaderinc"
