#include <stdint.h>

// Keep in sync with Info in heic.rs. Coded dimensions precede any crop.
struct info {
    uint32_t width, height, orientation, premultiplied;
    uint32_t coded_width, coded_height;
};
