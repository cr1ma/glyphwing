// The first pass combines the glow into a small image, the second one draws the whole screen.
cbuffer Params : register(b0) {
    float4 base;       // background rgb
    float4 halo;       // light spot rgb
    float4 grid_tile;
    float4 grid_ink;
    float2 screen;     // size in pixels
    float2 grid;       // number of cells
    uint   cell;       // cell size
    uint   tile;       // tile size without the gap
    float2 shrunk_size;
    float4 level[3];   // size of a downscaled copy and the row where it starts in `shrunk`
};
static const float STEPS = 2; // GLOW_STEPS in render.rs
SamplerState smooth : register(s0);

float4 vs_main(uint id : SV_VertexID) : SV_Position {
    return float4(id == 2 ? 3 : -1, id == 1 ? 3 : -1, 0, 1);
}

// Three downscaled copies of the cell light, one below another.
Texture2D<float4> shrunk : register(t0);

float3 stretched(float2 uv, float4 l) {
    float2 p = clamp(uv * l.xy, 0.5, l.xy - 0.5); // keep the neighboring copies out
    return shrunk.SampleLevel(smooth, (p + float2(0, l.z)) / shrunk_size, 0).rgb;
}

// Pixels of this image sit at cell corners. The kinks of the gradients fall on corners as well,
// so the second pass needs one sample instead of three.
float4 ps_glow(float4 pos : SV_Position) : SV_Target {
    float2 uv = (pos.xy - 0.5) / (grid * STEPS);
    return float4(stretched(uv, level[0]) * 0.26 + stretched(uv, level[1]) * 0.34 + stretched(uv, level[2]) * 0.40, 1);
}

Texture2D<uint2>  cells : register(t0);     // glyph, atlas row (255 = empty)
Texture2D<float4> glow  : register(t1);     // result of the first pass
Texture2D<uint2>  back  : register(t2);     // brightness 0..255, glyph (255 = none)
Texture2D<float4> atlas : register(t3);     // finished tiles, premultiplied alpha
Texture2D<float>  masks : register(t4);     // glyphs without color

float4 ps_main(float4 pos : SV_Position) : SV_Target {
    uint2 px = uint2(pos.xy);
    float2 at = pos.xy / cell;
    uint2 c = uint2(at), f = px - c * cell;

    float r = saturate(distance(pos.xy, screen * float2(0.55, 0.4)) / (length(screen) * 0.6));
    float3 col = lerp(base.rgb, halo.rgb, (1 - r) * (1 - r));

    uint2 b = back.Load(int3(c, 0));
    float q = b.x / 255.0;
    if (all(f < tile)) col = lerp(col, grid_tile.rgb, 0.025 + 0.045 * q);
    if (b.y != 255) col = lerp(col, grid_ink.rgb, masks.Load(int3(b.y * cell + f.x, f.y, 0)) * (0.05 + 0.12 * (q - 0.62)));

    uint2 id = cells.Load(int3(c, 0));
    if (id.y != 255) {
        float4 t = atlas.Load(int3(id * cell + f, 0));
        col = col * (1 - t.a) + t.rgb;
    }
    return float4(col + glow.SampleLevel(smooth, (at * STEPS + 0.5) / (grid * STEPS + 1), 0).rgb, 1);
}
