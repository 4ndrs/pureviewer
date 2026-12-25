uniform vec4 corners[4];
out vec2 uv;

void main() {
    vec4 corner = corners[gl_VertexID];
    gl_Position = vec4(corner.xy, 0.0, 1.0);
    uv = corner.zw;
}
