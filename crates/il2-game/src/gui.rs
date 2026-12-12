//! The original look's GUI pieces shared by the menus and the flight's pause menu: the
//! `GUIDialogClient` panel, bevelled plates, and the art they are drawn from.

use crate::hud::Hud;
use il2_vfs::Vfs;

/// The menu font's line height at scale 1 (the classic screens scale their labels from it).
pub const PX_LINE: f32 = 26.0;

/// The pictures the panel, plates and lamp buttons need (`GUI/game/*.tga`).
pub fn dialog_art(vfs: &Vfs) -> Vec<(String, il2_render::Image)> {
    [
        ("basic", "GUI/game/basicelements.tga"),
        ("buttons2", "GUI/game/buttons2.tga"),
        ("static", "GUI/game/staticelements.tga"),
        ("detail", "GUI/game/detail.tga"),
    ]
    .iter()
    .filter_map(|(k, path)| Some((k.to_string(), load(vfs, k, path)?)))
    .collect()
}

/// One GUI picture; `detail` becomes its darkening layer.
pub fn load(vfs: &Vfs, key: &str, path: &str) -> Option<il2_render::Image> {
    let d = vfs.read(path).ok()?;
    let mut img = il2_render::scene::decode_image(&d, path).ok()?;
    if key == "detail" {
        // `detail.mat`: the 8-bit picture is the alpha of a black layer scaled by
        // `ColorScale 0 0 0 0.15`, blended over the panel.
        for px in img.rgba.chunks_mut(4) {
            let v = px[3] as f32 * 0.15;
            px.copy_from_slice(&[0, 0, 0, v.round() as u8]);
        }
    }
    Some(img)
}

/// `GUIDialogClient`'s panel: the bevel of `basicelements`, the tiled detail texture and
/// bolts from `staticelements` around the edge, one per ~156 px.
pub fn panel(hud: &mut Hud, x: f32, y: f32, w: f32, h: f32) {
    bevel(hud, "panel", x, y, w, h);
    // Detail, one texel per pixel, tiled.
    let (tw, th) = (128.0, 128.0);
    let mut ty = 0.0;
    while ty < h - 6.0 {
        let mut tx = 0.0;
        let dh = (h - 6.0 - ty).min(th);
        while tx < w - 6.0 {
            let dw = (w - 6.0 - tx).min(tw);
            hud.image(
                "detail",
                [0.0, 0.0, dw, dh],
                x + 3.0 + tx,
                y + 3.0 + ty,
                x + 3.0 + tx + dw,
                y + 3.0 + ty + dh,
                [1.0; 4],
            );
            tx += tw;
        }
        ty += th;
    }
    // Bolts: 16 px pictures, centred on the inner edge of the frame.
    let (l, t) = (15.0, 15.0);
    let (rx, ry) = (x + l - 8.0, y + t - 8.0);
    let (rw, rh) = (w - 2.0 * l + 4.0, h - 2.0 * t + 4.0);
    let nx = ((rw / 156.0).round() as i32).max(1);
    let ny = ((rh / 156.0).round() as i32).max(1);
    let mut k = 0;
    let mut bolt = |hud: &mut Hud, bx: f32, by: f32| {
        hud.image(
            "static",
            [(k % 8) as f32 * 16.0, 32.0, 16.0, 16.0],
            bx.round(),
            by.round(),
            bx.round() + 16.0,
            by.round() + 16.0,
            [1.0; 4],
        );
        k += 1;
    };
    for i in 0..=nx {
        let bx = rx + i as f32 * rw / nx as f32;
        bolt(hud, bx, ry);
        bolt(hud, bx, ry + rh);
    }
    for j in 1..ny {
        let by = ry + j as f32 * rh / ny as f32;
        bolt(hud, rx, by);
        bolt(hud, rx + rw, by);
    }
}

/// A bevelled plate from `basicelements` (`GBevel`: outer and inner rectangles; the
/// corners keep their size, the edges and middle stretch).
pub fn bevel(hud: &mut Hud, kind: &str, x: f32, y: f32, w: f32, h: f32) {
    let (o, i) = match kind {
        "red" => ([64.0, 192.0, 32.0, 32.0], [69.0, 197.0, 22.0, 22.0]),
        "black" => ([32.0, 192.0, 32.0, 32.0], [41.0, 201.0, 14.0, 14.0]),
        "button_up" => ([160.0, 160.0, 32.0, 32.0], [172.0, 172.0, 8.0, 8.0]),
        "button_down" => ([192.0, 160.0, 32.0, 32.0], [204.0, 172.0, 8.0, 8.0]),
        "combo_down" => ([32.0, 240.0, 16.0, 16.0], [35.0, 243.0, 10.0, 10.0]),
        "combo_up" => ([32.0, 224.0, 16.0, 16.0], [36.0, 228.0, 8.0, 8.0]),
        _ => ([224.0, 192.0, 32.0, 32.0], [239.0, 207.0, 2.0, 2.0]),
    };
    let (l, t) = (i[0] - o[0], i[1] - o[1]);
    let (r, b) = (o[2] - i[2] - l, o[3] - i[3] - t);
    let cols = [
        (o[0], l, x, l),
        (i[0], i[2], x + l, w - l - r),
        (i[0] + i[2], r, x + w - r, r),
    ];
    let rows = [
        (o[1], t, y, t),
        (i[1], i[3], y + t, h - t - b),
        (i[1] + i[3], b, y + h - b, b),
    ];
    for (sy, sh, dy, dh) in rows {
        for (sx, sw, dx, dw) in cols {
            hud.image(
                "basic",
                [sx, sy, sw, sh],
                dx,
                dy,
                dx + dw,
                dy + dh,
                [1.0; 4],
            );
        }
    }
}
