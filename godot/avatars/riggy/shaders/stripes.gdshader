shader_type spatial;
#define MAIN_PAINT mix(stripe_dark_color, stripe_color, stripes_plain)
#define ACCENT_PAINT stripe_color
#include "painted.gdshaderinc"
