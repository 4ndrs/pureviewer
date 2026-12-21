#include <setjmp.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#include <jpeglib.h>

struct pv_jpeg {
    struct jpeg_decompress_struct decoder;
    struct jpeg_error_mgr errors;
    jmp_buf failure;
    FILE *file;
    size_t remaining;
    void *(*small)(j_common_ptr, int, size_t);
    void *(*large)(j_common_ptr, int, size_t);
    JSAMPARRAY (*samples)(j_common_ptr, int, JDIMENSION, JDIMENSION);
};

static void fail(j_common_ptr common) {
    struct pv_jpeg *jpeg = common->client_data;
    longjmp(jpeg->failure, 1);
}

static void message(j_common_ptr common, int level) {
    if (level < 0)
        fail(common);
}

// jmemmgr.c in the pinned codec adds up to 5,000 bytes for a subsequent
// small pool, plus alignment and headers. The first pools and codec bootstrap
// are charged separately by the caller's fixed scratch reservation.
#define SMALL_POOL_OVERHEAD 5256
#define LARGE_POOL_OVERHEAD 256

static void charge(j_common_ptr common, size_t bytes, size_t overhead) {
    struct pv_jpeg *jpeg = common->client_data;
    if (jpeg->remaining < overhead || bytes > jpeg->remaining - overhead)
        fail(common);
    jpeg->remaining -= bytes + overhead;
}

static void *small(j_common_ptr common, int pool, size_t bytes) {
    struct pv_jpeg *jpeg = common->client_data;
    charge(common, bytes, SMALL_POOL_OVERHEAD);
    return jpeg->small(common, pool, bytes);
}

static void *large(j_common_ptr common, int pool, size_t bytes) {
    struct pv_jpeg *jpeg = common->client_data;
    charge(common, bytes, LARGE_POOL_OVERHEAD);
    return jpeg->large(common, pool, bytes);
}

static JSAMPARRAY samples(j_common_ptr common, int pool, JDIMENSION width, JDIMENSION height) {
    struct pv_jpeg *jpeg = common->client_data;
    // The pinned implementation uses one static small allocation for the
    // pointer array and static large allocations of aligned groups of rows.
    // Charge a separate large allocation for every row, even when grouped.
    size_t row = ((size_t)width + 128) * sizeof(JSAMPLE) + sizeof(JSAMPROW) + LARGE_POOL_OVERHEAD;
    if (height > SIZE_MAX / row)
        fail(common);
    charge(common, row * height, SMALL_POOL_OVERHEAD);
    return jpeg->samples(common, pool, width, height);
}

static JBLOCKARRAY blocks(j_common_ptr common, int pool, JDIMENSION width, JDIMENSION height) {
    (void)pool;
    (void)width;
    (void)height;
    fail(common);
    return NULL;
}

static jvirt_barray_ptr virtual_blocks(j_common_ptr common, int pool, boolean zero,
                                     JDIMENSION width, JDIMENSION height, JDIMENSION access) {
    (void)access;
    (void)zero;
    blocks(common, pool, width, height);
    return NULL;
}

static jvirt_sarray_ptr virtual_samples(j_common_ptr common, int pool, boolean zero,
                                      JDIMENSION width, JDIMENSION height, JDIMENSION access) {
    (void)access;
    (void)zero;
    blocks(common, pool, width, height);
    return NULL;
}

void pv_jpeg_close(struct pv_jpeg *jpeg) {
    jpeg_destroy_decompress(&jpeg->decoder);
    if (jpeg->file)
        fclose(jpeg->file);
    free(jpeg);
}

struct pv_jpeg *pv_jpeg_open(const char *path, size_t allowance, uint32_t dimensions[2]) {
    struct pv_jpeg *jpeg = calloc(1, sizeof(*jpeg));
    if (!jpeg)
        return NULL;
    if (setjmp(jpeg->failure)) {
        pv_jpeg_close(jpeg);
        return NULL;
    }
    jpeg->file = fopen(path, "rb");
    if (!jpeg->file) {
        free(jpeg);
        return NULL;
    }
    jpeg->remaining = allowance;
    jpeg->decoder.err = jpeg_std_error(&jpeg->errors);
    jpeg->errors.error_exit = fail;
    jpeg->errors.emit_message = message;
    jpeg->decoder.client_data = jpeg;
    jpeg_create_decompress(&jpeg->decoder);
    jpeg->small = jpeg->decoder.mem->alloc_small;
    jpeg->large = jpeg->decoder.mem->alloc_large;
    jpeg->samples = jpeg->decoder.mem->alloc_sarray;
    jpeg->decoder.mem->alloc_small = small;
    jpeg->decoder.mem->alloc_large = large;
    jpeg->decoder.mem->alloc_sarray = samples;
    jpeg->decoder.mem->alloc_barray = blocks;
    jpeg->decoder.mem->request_virt_barray = virtual_blocks;
    jpeg->decoder.mem->request_virt_sarray = virtual_samples;
    jpeg_stdio_src(&jpeg->decoder, jpeg->file);
    jpeg_save_markers(&jpeg->decoder, JPEG_APP0 + 1, 0xffff);
    if (jpeg_read_header(&jpeg->decoder, TRUE) != JPEG_HEADER_OK ||
        jpeg_has_multiple_scans(&jpeg->decoder) ||
        (jpeg->decoder.num_components != 1 && jpeg->decoder.num_components != 3))
        fail((j_common_ptr)&jpeg->decoder);
    jpeg->decoder.out_color_space = JCS_EXT_RGBA;
    dimensions[0] = jpeg->decoder.image_width;
    dimensions[1] = jpeg->decoder.image_height;
    return jpeg;
}

const uint8_t *pv_jpeg_exif(struct pv_jpeg *jpeg, size_t *length) {
    for (jpeg_saved_marker_ptr mark = jpeg->decoder.marker_list; mark; mark = mark->next) {
        const unsigned char prefix[] = {'E', 'x', 'i', 'f', 0, 0};
        if (mark->data_length <= sizeof(prefix))
            continue;
        size_t i = 0;
        while (i < sizeof(prefix) && prefix[i] == mark->data[i])
            ++i;
        if (i == sizeof(prefix)) {
            *length = mark->data_length - sizeof(prefix);
            return mark->data + sizeof(prefix);
        }
    }
    return NULL;
}

int pv_jpeg_decode(struct pv_jpeg *jpeg, unsigned divisor, size_t allowance,
                   uint32_t width, uint32_t height, uint8_t *rgba, size_t len,
                   int (*cancelled)(const void *), const void *token) {
    if (setjmp(jpeg->failure))
        return 0;
    j_decompress_ptr decoder = &jpeg->decoder;
    jpeg->remaining += allowance;
    decoder->scale_num = 1;
    decoder->scale_denom = divisor;
    jpeg_calc_output_dimensions(decoder);
    if (width != decoder->output_width || height != decoder->output_height ||
        !width || !height || len / 4 / width != height || cancelled(token))
        return 0;
    if (!jpeg_start_decompress(decoder) || decoder->output_components != 4)
        return 0;
    for (uint32_t y = 0; y < height; ++y) {
        if (cancelled(token))
            return 0;
        JSAMPROW row = rgba + (size_t)y * width * 4;
        if (jpeg_read_scanlines(decoder, &row, 1) != 1)
            return 0;
    }
    return jpeg_finish_decompress(decoder);
}
