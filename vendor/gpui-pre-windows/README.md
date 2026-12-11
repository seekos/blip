# GPUI Windows backend

This is `gpui-pre-windows` 0.3.9 from crates.io (Zed revision `93d745668805029476e6d7fbb19652116fed51de`). For a Windows target built on a non-Windows host, the renderer embeds the shader bytecode in `precompiled/`. The native Windows build uses upstream's shader compilation.

Regenerate the bytecode when updating the crate or its HLSL files. The checked-in files were built with `fxc.exe` from Windows SDK 10.0.26100.4948. In PowerShell, run the following from this directory after adding the Windows SDK's `fxc.exe` to `PATH`.

```powershell
$modules = @(
    "quad", "shadow", "underline", "path_rasterization", "path_sprite",
    "monochrome_sprite", "subpixel_sprite", "polychrome_sprite", "emoji_rasterization"
)
foreach ($module in $modules) {
    $source = if ($module -eq "emoji_rasterization") {
        "src/color_text_raster.hlsl"
    } else {
        "src/shaders.hlsl"
    }
    fxc.exe /T vs_4_1 /E "${module}_vertex" /Fo "precompiled/${module}_vs.cso" /O3 $source
    if ($LASTEXITCODE -ne 0) { throw "Vertex shader compilation failed for $module" }
    fxc.exe /T ps_4_1 /E "${module}_fragment" /Fo "precompiled/${module}_ps.cso" /O3 $source
    if ($LASTEXITCODE -ne 0) { throw "Fragment shader compilation failed for $module" }
}
```
