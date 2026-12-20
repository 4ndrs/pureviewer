#include <ImageIO/ImageIO.h>
#include <string.h>

#include "heic.h"

static uint32_t number(CFDictionaryRef properties, CFStringRef key) {
    CFNumberRef value = CFDictionaryGetValue(properties, key);
    int n = 0;
    if (value && CFGetTypeID(value) == CFNumberGetTypeID() &&
        CFNumberGetValue(value, kCFNumberIntType, &n) && n > 0) return n;
    return 0;
}

CGImageSourceRef pv_open(const char *path, struct info *info) {
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(NULL, (const UInt8 *)path, strlen(path), false);
    if (!url) return NULL;
    CGImageSourceRef source = CGImageSourceCreateWithURL(url, NULL);
    CFRelease(url);
    if (!source) return NULL;
    CFStringRef type = CGImageSourceGetType(source);
    if (type && (CFEqual(type, CFSTR("public.heic")) || CFEqual(type, CFSTR("public.heif")))) {
        size_t index = CGImageSourceGetPrimaryImageIndex(source);
        CFDictionaryRef props = CGImageSourceCopyPropertiesAtIndex(source, index, NULL);
        if (props) {
            info->width = number(props, kCGImagePropertyPixelWidth);
            info->height = number(props, kCGImagePropertyPixelHeight);
            info->orientation = number(props, kCGImagePropertyOrientation);
            info->premultiplied = 1;
            CFRelease(props);
            return source;
        }
    }
    CFRelease(source);
    return NULL;
}

void pv_close(CGImageSourceRef source) { CFRelease(source); }

int pv_decode(CGImageSourceRef source, uint32_t width, uint32_t height, uint8_t *rgba) {
    CGImageRef image = CGImageSourceCreateImageAtIndex(source, CGImageSourceGetPrimaryImageIndex(source), NULL);
    if (!image) return 1;
    int result = 1;
    if (CGImageGetWidth(image) == width && CGImageGetHeight(image) == height) {
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        if (space) {
            CGContextRef context = CGBitmapContextCreate(rgba, width, height, 8, width * 4,
                space, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
            CGColorSpaceRelease(space);
            if (context) {
                CGContextDrawImage(context, CGRectMake(0, 0, width, height), image);
                CGContextRelease(context);
                result = 0;
            }
        }
    }
    CGImageRelease(image);
    return result;
}
