// Direct3D shader bytecode for builds on non-Windows hosts.
const QUAD_VERTEX_BYTES: &[u8] = include_bytes!("../precompiled/quad_vs.cso");
const QUAD_FRAGMENT_BYTES: &[u8] = include_bytes!("../precompiled/quad_ps.cso");
const SHADOW_VERTEX_BYTES: &[u8] = include_bytes!("../precompiled/shadow_vs.cso");
const SHADOW_FRAGMENT_BYTES: &[u8] = include_bytes!("../precompiled/shadow_ps.cso");
const UNDERLINE_VERTEX_BYTES: &[u8] = include_bytes!("../precompiled/underline_vs.cso");
const UNDERLINE_FRAGMENT_BYTES: &[u8] = include_bytes!("../precompiled/underline_ps.cso");
const PATH_RASTERIZATION_VERTEX_BYTES: &[u8] =
    include_bytes!("../precompiled/path_rasterization_vs.cso");
const PATH_RASTERIZATION_FRAGMENT_BYTES: &[u8] =
    include_bytes!("../precompiled/path_rasterization_ps.cso");
const PATH_SPRITE_VERTEX_BYTES: &[u8] = include_bytes!("../precompiled/path_sprite_vs.cso");
const PATH_SPRITE_FRAGMENT_BYTES: &[u8] = include_bytes!("../precompiled/path_sprite_ps.cso");
const MONOCHROME_SPRITE_VERTEX_BYTES: &[u8] =
    include_bytes!("../precompiled/monochrome_sprite_vs.cso");
const MONOCHROME_SPRITE_FRAGMENT_BYTES: &[u8] =
    include_bytes!("../precompiled/monochrome_sprite_ps.cso");
const SUBPIXEL_SPRITE_VERTEX_BYTES: &[u8] = include_bytes!("../precompiled/subpixel_sprite_vs.cso");
const SUBPIXEL_SPRITE_FRAGMENT_BYTES: &[u8] =
    include_bytes!("../precompiled/subpixel_sprite_ps.cso");
const POLYCHROME_SPRITE_VERTEX_BYTES: &[u8] =
    include_bytes!("../precompiled/polychrome_sprite_vs.cso");
const POLYCHROME_SPRITE_FRAGMENT_BYTES: &[u8] =
    include_bytes!("../precompiled/polychrome_sprite_ps.cso");
const EMOJI_RASTERIZATION_VERTEX_BYTES: &[u8] =
    include_bytes!("../precompiled/emoji_rasterization_vs.cso");
const EMOJI_RASTERIZATION_FRAGMENT_BYTES: &[u8] =
    include_bytes!("../precompiled/emoji_rasterization_ps.cso");
