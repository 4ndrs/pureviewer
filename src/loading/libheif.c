#include <libheif/heif.h>
#include <stdlib.h>
#include <string.h>

#include "heic.h"

struct heif_image_handle *pv_open(const char *path, struct info *info) {
    if (heif_init(NULL).code != heif_error_Ok) return NULL;
    struct heif_context *context = heif_context_alloc();
    struct heif_image_handle *handle = NULL;
    if (context && !heif_context_read_from_file(context, path, NULL).code &&
        !heif_context_get_primary_image_handle(context, &handle).code) {
        info->coded_width = heif_image_handle_get_ispe_width(handle);
        info->coded_height = heif_image_handle_get_ispe_height(handle);
        info->width = heif_image_handle_get_width(handle);
        info->height = heif_image_handle_get_height(handle);
        info->premultiplied = heif_image_handle_is_premultiplied_alpha(handle);
    }
    if (context) heif_context_free(context);
    if (!handle) heif_deinit();
    return handle;
}

void pv_close(struct heif_image_handle *handle) {
    heif_image_handle_release(handle);
    heif_deinit();
}

int pv_decode(struct heif_image_handle *handle, uint32_t width, uint32_t height, uint8_t *rgba) {
    if (!heif_have_decoder_for_format(heif_compression_HEVC)) return 2;
    struct heif_image *image = NULL;
    struct heif_decoding_options *options = heif_decoding_options_alloc();
    if (!options) return 1;
    options->strict_decoding = 1;
    struct heif_error error = heif_decode_image(handle, &image, heif_colorspace_RGB,
                                                heif_chroma_interleaved_RGBA, options);
    heif_decoding_options_free(options);
    if (error.code) return 1;
    int result = 1;
    int stride = 0;
    const uint8_t *plane = heif_image_get_plane_readonly(image, heif_channel_interleaved, &stride);
    if (plane && stride >= (int)(width * 4) &&
        heif_image_get_width(image, heif_channel_interleaved) == (int)width &&
        heif_image_get_height(image, heif_channel_interleaved) == (int)height) {
        for (size_t y = 0; y < height; ++y)
            memcpy(rgba + y * width * 4, plane + y * stride, width * 4);
        result = 0;
    }
    heif_image_release(image);
    return result;
}
