#import "../src/file_drag.m"
#include <assert.h>

int main(void) {
    @autoreleasepool {
        // A square with translucent red above green, surrounded by blue.
        // Test the image AppKit owns after the gallery releases its buffer.
        for (int tall = 0; tall <= 1; ++tall) {
            size_t width = tall ? 16 : 48, height = tall ? 48 : 16;
            size_t left = (width - 16) / 2, top = (height - 16) / 2;
            uint8_t rgba[48 * 16 * 4];
            for (size_t y = 0; y < height; ++y) {
                for (size_t x = 0; x < width; ++x) {
                    uint8_t *pixel = rgba + (y * width + x) * 4;
                    if (x < left || x >= left + 16 || y < top || y >= top + 16)
                        memcpy(pixel, (uint8_t[]){0, 0, 255, 255}, 4);
                    else if (y < top + 8) memcpy(pixel, (uint8_t[]){128, 0, 0, 128}, 4);
                    else memcpy(pixel, (uint8_t[]){0, 255, 0, 255}, 4);
                }
            }
            NativeTile tile = {-12, -24, 128, (float)left / width, (float)top / height,
                               16.f / width, 16.f / height};
            NSImage *image = dragImage(rgba, width, height, tile);
            memset(rgba, 0, sizeof(rgba));
            assert(NSEqualSizes(image.size, NSMakeSize(128, 128)));
            NSBitmapImageRep *bitmap = (id)image.representations.firstObject;
            assert(NSEqualSizes(bitmap.size, image.size));
            assert(bitmap.pixelsWide == 256 && bitmap.pixelsHigh == 256);
            assert(!memcmp(bitmap.bitmapData + 64 * bitmap.bytesPerRow + 32 * 4,
                           (uint8_t[]){128, 0, 0, 128}, 4));
            assert(!memcmp(bitmap.bitmapData + 192 * bitmap.bytesPerRow + 224 * 4,
                           (uint8_t[]){0, 255, 0, 255}, 4));
            NSPoint press = NSMakePoint(150, 250);
            NSPoint offset = NSMakePoint(tile.x, tile.y);
            assert(NSEqualRects(dragFrame(press, offset, image.size, YES), NSMakeRect(138, 226, 128, 128)));
            assert(NSEqualRects(dragFrame(press, offset, image.size, NO), NSMakeRect(138, 146, 128, 128)));
        }
        assert(!dragImage(NULL, 0, 0, (NativeTile){0}));
    }
}
