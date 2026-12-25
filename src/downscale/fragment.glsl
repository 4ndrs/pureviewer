#ifdef GL_ES
precision highp float;
#endif
uniform sampler2D image_texture;
uniform float tap;
in vec2 uv;
out vec4 color;

void main() {
    // Each sample covers half the output pixel's span in each direction.
    vec2 dx = dFdx(uv);
    vec2 dy = dFdy(uv);
    vec2 x = dx * tap;
    vec2 y = dy * tap;
    color = 0.25 * (
        textureGrad(image_texture, uv + x + y, dx * 0.5, dy * 0.5) +
        textureGrad(image_texture, uv + x - y, dx * 0.5, dy * 0.5) +
        textureGrad(image_texture, uv - x + y, dx * 0.5, dy * 0.5) +
        textureGrad(image_texture, uv - x - y, dx * 0.5, dy * 0.5)
    );

    // Match egui_glow's gamma-space interleaved gradient dithering.
    float f = dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715));
    float noise = fract(52.9829189 * fract(f));
    color.rgb += (noise - 0.5) * 0.95 / 255.0;
}
