#import <AppKit/AppKit.h>

// Keep AppKit's sampling session outside the egui drawing callback.
void pureviewer_sample_color(void *context,
                             void (*finish)(void *, int, double, double, double)) {
    dispatch_async(dispatch_get_main_queue(), ^{
        static BOOL active;
        if (@available(macOS 10.15, *)) {
            if (!active) {
                active = YES;
                [[NSColorSampler new] showSamplerWithSelectionHandler:^(NSColor *color) {
                    active = NO;
                    NSColor *rgb = [color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
                    if (rgb) {
                        finish(context, 0, rgb.redComponent, rgb.greenComponent, rgb.blueComponent);
                    } else {
                        finish(context, color ? 2 : 1, 0, 0, 0);
                    }
                }];
                return;
            }
        }
        finish(context, 2, 0, 0, 0);
    });
}
